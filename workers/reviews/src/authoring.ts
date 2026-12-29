import { encode, field, object, Refusal, type Bytes } from "../../shared/bytes.ts";
import { day, semester } from "../../shared/calendar.ts";
import { catalog } from "./catalog.ts";
import { banned, changePen, isRecord, registered, registeredPen, stageFolder } from "./pens.ts";
import type { Service } from "./service.ts";
import type { Named } from "./ai.ts";
import { choosable, counted } from "./tags.ts";
import { blob, listAll, randomBelow, type Vault } from "./vault.ts";

export const NEW_PER_SEMESTER = 150;
const TEXT_LIMIT = 500;
/** Above any class: research seminars name some eighty teachers. */
const TEACHERS_LIMIT = 200;
/** What an author sends is public within this many nights. */
const SPREAD_DAYS = 3;

/** What an author chose. */
interface Chosen {
  tags: string[];
  aiDropped: string[];
  year: number | null;
  teachers: string[] | null;
  score: number | null;
}

/** The same as it will stand in the database, with the tags a moderator took
 * off because they do not fit the text. */
export interface Facts extends Chosen {
  removed: string[];
}

/** One review on its way, sealed in the bucket. Its facts and its text
 * travel apart: the text waits for a person, the facts do not. */
export interface Staged {
  pen: string;
  subject: string;
  /** `day` is the night that publishes them, or null while a person has to
   * look at a teacher the catalog does not know. */
  facts?: Facts & {
    day: string | null;
    clearText: boolean;
    /** It names other teachers or another year and has a new text, so it waits
     * for a person's decision on that text: the public one stands under the
     * teachers it was written of, and goes when they do. */
    movesText: boolean;
  };
  text?: {
    state: "pending" | "returned" | "approved";
    body: string;
    lang: string;
    reason?: string;
    day?: string;
    /** The tags the model compared with the text, and those it contradicts. */
    checked?: { tags: string[]; conflicts: Named[] };
  };
  /** The night that deletes the review. */
  remove?: string;
}

export interface Stored extends Facts {
  id: string;
  state: "public" | "hidden";
  aiTags: string[];
  body: string | null;
}

/** One of the next nights, so that what arrived together does not appear
 * together. */
export const someNight = (): string => day(1 + randomBelow(SPREAD_DAYS));

export const stageKey = async (
  vault: Vault,
  pen: string,
  subject: string,
): Promise<string> =>
  (await stageFolder(vault, pen)) +
  encode(await vault.name("stage", pen, subject));

/** Why one draft of a request was not taken; the others still are. */
interface Refused {
  subject: string;
  code: "invalid-review" | "unknown-subject" | "quota";
}

interface Draft extends Chosen {
  subject: string;
  text: string | null;
}

function draft(value: Record<string, unknown>): Draft | undefined {
  const { subject, tags, aiDropped, year, teachers, score, text } =
    value;
  const strings = (list: unknown, most: number): list is string[] =>
    Array.isArray(list) &&
    list.length <= most &&
    list.every((item) => typeof item === "string" && item.length <= 100);
  const integer = (number: unknown, least: number, most: number) =>
    number === null ||
    (Number.isInteger(number) &&
      (number as number) >= least &&
      (number as number) <= most);
  if (
    typeof subject !== "string" ||
    !strings(tags, 60) ||
    !choosable(tags) ||
    !strings(aiDropped, 60) ||
    !integer(year, 2000, Number(day().slice(0, 4))) ||
    !(teachers === null || (strings(teachers, TEACHERS_LIMIT) && teachers.length > 0)) ||
    !integer(score, 0, 100) ||
    !(
      text === null ||
      (typeof text === "string" &&
        text.trim() !== "" &&
        [...text].length <= TEXT_LIMIT)
    ) ||
    (tags.length === 0 && score === null && text === null)
  ) {
    return undefined;
  }
  return { subject, tags, aiDropped, year, teachers, score, text } as Draft;
}

/** Japanese has kana, Chinese has only Han; anything else counts as
 * English. */
function language(text: string): string {
  if (/[\p{Script=Hiragana}\p{Script=Katakana}]/u.test(text)) return "ja";
  return /\p{Script=Han}/u.test(text) ? "zh" : "en";
}

export async function stored(
  { env, vault }: Service,
  pen: string,
  subject: string,
): Promise<Stored | undefined> {
  const row = await env.DB.prepare("SELECT * FROM review WHERE key = ?1")
    .bind(await vault.name("review", pen, subject))
    .first<Record<string, unknown>>();
  return row ? opened(vault, row) : undefined;
}

export async function opened(vault: Vault, row: Record<string, unknown>): Promise<Stored> {
  const list = (value: unknown): string[] =>
    value === null ? [] : JSON.parse(value as string);
  return {
    id: row.id as string,
    state: row.state as Stored["state"],
    tags: list(row.tags),
    aiTags: list(row.ai_tags),
    aiDropped: list(row.ai_dropped),
    removed: list(row.removed),
    year: row.year as number | null,
    teachers: row.teachers === null ? null : list(row.teachers),
    score:
      row.score === null ? null : await vault.open<number>("score", blob(row.score)),
    body: row.body as string | null,
  };
}

/** Takes the reviews it can and answers why it refused the others. */
export async function submit(service: Service, pen: string, bytes: Bytes): Promise<Refused[]> {
  const { reviews } = object(bytes);
  const invalid = new Refusal(400, "invalid-request");
  if (
    !Array.isArray(reviews) ||
    reviews.length === 0 ||
    reviews.length > NEW_PER_SEMESTER ||
    !reviews.every((item) => /^[0-9a-f]{8}$/.test(item?.subject)) ||
    new Set(reviews.map((item) => item.subject)).size !== reviews.length
  ) {
    throw invalid;
  }
  const { subjects } = await catalog(service.env);
  const term = semester();
  let refused: Refused[] = [];
  let taken: Draft[] = [];
  // Counted first: a lost connection may cost a place, never gain one.
  await changePen(service, pen, (stored) => {
    const record = registered(stored);
    if (banned(record)) {
      throw new Refusal(403, "suspended", { until: record.ban?.until });
    }
    refused = [];
    taken = [];
    const known = [...record.subjects];
    let used = record.quota[term] ?? 0;
    for (const item of reviews) {
      const { subject } = item;
      const review = draft(item);
      if (!review) {
        refused.push({ subject, code: "invalid-review" });
        continue;
      }
      if (!known.includes(subject)) {
        if (!subjects[subject] || subjects[subject].mergedInto) {
          refused.push({ subject, code: "unknown-subject" });
          continue;
        }
        if (used >= NEW_PER_SEMESTER) {
          refused.push({ subject, code: "quota" });
          continue;
        }
        used += 1;
        known.push(subject);
      }
      taken.push(review);
    }
    return { ...record, quota: { [term]: used }, subjects: known };
  });
  const take = async ({ subject, text, ...chosen }: Draft) => {
    const published = await stored(service, pen, subject);
    await service.change<Staged>(
      await stageKey(service.vault, pen, subject),
      (before) => {
        // Names of the catalog, and those a person has looked at already.
        const teachers = [
          ...(subjects[subject]?.teachers ?? []),
          ...(published?.teachers ?? []),
          ...((before?.facts?.day && before.facts.teachers) || []),
        ];
        // What was taken off stays off this text, unless its author chooses it again.
        const same =
          text !== null && text === (before?.text?.body ?? published?.body);
        const removed = same
          ? ((before?.facts ?? published)?.removed ?? [])
          : [];
        const review: Staged = {
          pen,
          subject,
          facts: {
            ...chosen,
            removed: removed.filter((tag) => !chosen.tags.includes(tag)),
            day:
              (chosen.teachers?.every((name) => teachers.includes(name)) ??
              true)
                ? someNight()
                : null,
            clearText: text === null,
            movesText:
              text !== null &&
              published !== undefined &&
              published.body !== null &&
              text !== published.body &&
              (chosen.year !== published.year ||
                JSON.stringify(chosen.teachers) !== JSON.stringify(published.teachers)),
          },
        };
        if (text !== null && text !== published?.body) {
          review.text =
            before?.text?.body === text
              ? before.text
              : { state: "pending", body: text, lang: language(text) };
        }
        return review;
      },
    );
  };
  await Promise.all(taken.map(take));
  return refused;
}

export async function remove(service: Service, pen: string, bytes: Bytes): Promise<void> {
  const { subject } = object(bytes);
  const record = await registeredPen(service, pen);
  if (typeof subject !== "string" || !record.subjects.includes(subject)) {
    throw new Refusal(404, "not-found");
  }
  await service.change<Staged>(await stageKey(service.vault, pen, subject), () => ({
    pen,
    subject,
    remove: someNight(),
  }));
}

/** Everything of one pen: what is public and what is on its way. */
export async function mine(
  service: Service,
  pen: string,
): Promise<Record<string, unknown>> {
  const record = await registeredPen(service, pen);
  const waiting = new Map<string, Staged>();
  const folder = await listAll(service.env.BUCKET, await stageFolder(service.vault, pen));
  await Promise.all(
    folder.map(async ({ key }) => {
      if (isRecord(key)) return;
      const review = await service.staged<Staged>(key);
      if (review) waiting.set(review.value.subject, review.value);
    }),
  );
  const rows = await Promise.all(
    record.subjects.map((subject) => stored(service, pen, subject)),
  );
  const reviews = [];
  for (const [at, subject] of record.subjects.entries()) {
    const next = waiting.get(subject);
    const now = rows[at];
    if (next?.remove || (!next && !now)) continue;
    const facts = next?.facts ?? now;
    reviews.push({
      subject,
      tags: facts?.tags ?? [],
      aiTags: counted(
        now?.aiTags ?? [],
        facts?.tags ?? [],
        facts?.aiDropped ?? [],
      ),
      aiDropped: facts?.aiDropped ?? [],
      removedTags: facts?.removed ?? [],
      year: facts?.year ?? null,
      teachers: facts?.teachers ?? null,
      score: facts?.score ?? null,
      text: next?.text?.body ?? (next?.facts?.clearText ? null : (now?.body ?? null)),
      state: reviewState(next, now),
      reason: next?.text?.reason ?? null,
    });
  }
  const suspended = banned(record) ? record.ban?.until : undefined;
  return {
    suspendedUntil: suspended ?? null,
    // What an author who objects passes on: a moderator can lift the suspension
    // with it, this one only, and learns neither the pen nor what it wrote.
    suspensionCode: suspended
      ? encode(await service.vault.seal("suspension", { pen, until: suspended }))
      : null,
    warning:
      record.warning && day() < record.warning.until
        ? record.warning.reason
        : null,
    reviews,
  };
}

/** The one state of a review as its author sees it: waiting for a person, on
 * its way, or public. Null when its text was returned and it says nothing
 * else, so that none of it is public. */
function reviewState(
  next?: Staged,
  now?: Stored,
): "pending" | "waiting" | "public" | null {
  const facts = next?.facts ?? now;
  const text = next?.text?.state;
  const published = now?.body && !next?.facts?.clearText ? now.state : undefined;
  const says = facts && (facts.tags.length > 0 || facts.score !== null);
  if (!says && !published && (!text || text === "returned")) return null;
  if (
    text === "pending" ||
    next?.facts?.day === null ||
    // Held back by a moderator, unless an approved text takes its place.
    (published === "hidden" && text !== "approved")
  ) {
    return "pending";
  }
  return next?.facts || text === "approved" ? "waiting" : "public";
}

/** Ends an identity, for good: its account first, which only the identity
 * service knows, then the pen. So a closed pen always has a closed account, and
 * after a failure the author, who still has the identity, asks again. The night
 * does the rest once no request is under way, so that a review sent at the same
 * moment is seen too. The bare record stays: its certificate, which still
 * verifies, registers the pen no more.
 *
 * What closes the account passes through here and is neither kept nor logged:
 * beside the pen it would say whose the pen is. */
export async function close(service: Service, pen: string, bytes: Bytes): Promise<void> {
  const { manageKey, leave } = object(bytes);
  await service.env.IDENTITY.leave(field(manageKey, 32), field(leave, 64));
  await changePen(service, pen, (record) => {
    if (!record) throw new Refusal(403, "not-registered");
    return { ...record, closed: true };
  });
}
