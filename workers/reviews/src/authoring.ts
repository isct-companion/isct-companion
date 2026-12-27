import { encode, object, Refusal, type Bytes } from "../../shared/bytes.ts";
import { day, semester } from "../../shared/calendar.ts";
import { catalog } from "./catalog.ts";
import { banned, changePen, isRecord, registered, registeredPen, stageFolder } from "./pens.ts";
import type { Service } from "./service.ts";
import { choosable } from "./tags.ts";
import { blob, listAll, randomBelow, type Vault } from "./vault.ts";

export const NEW_PER_SEMESTER = 150;
const TEXT_LIMIT = 500;
/** Above any class: research seminars name some eighty teachers. */
const TEACHERS_LIMIT = 200;
/** What an author sends is public within this many nights. */
const SPREAD_DAYS = 3;

/** What an author chose, as it will stand in the database. */
export interface Facts {
  tags: string[];
  aiDropped: string[];
  year: number | null;
  teachers: string[] | null;
  score: number | null;
}

/** One review on its way, sealed in the bucket. Its facts and its text
 * travel apart: the text waits for a person, the facts do not. */
export interface Staged {
  pen: string;
  subject: string;
  /** `day` is the night that publishes them, or null while a person has to
   * look at a teacher the catalog does not know. */
  facts?: Facts & { day: string | null; clearText: boolean };
  text?: {
    state: "pending" | "returned" | "approved";
    body: string;
    lang: string;
    reason?: string;
    day?: string;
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

interface Draft extends Facts {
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

async function stored(
  { env, vault }: Service,
  pen: string,
  subject: string,
): Promise<Stored | undefined> {
  const row = await env.DB.prepare("SELECT * FROM review WHERE key = ?1")
    .bind(await vault.name("review", pen, subject))
    .first<Record<string, unknown>>();
  if (!row) return undefined;
  const list = (value: unknown): string[] =>
    value === null ? [] : JSON.parse(value as string);
  return {
    id: row.id as string,
    state: row.state as Stored["state"],
    tags: list(row.tags),
    aiTags: list(row.ai_tags),
    aiDropped: list(row.ai_dropped),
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
  for (const { subject, text, ...chosen } of taken) {
    const published = await stored(service, pen, subject);
    const teachers = subjects[subject]?.teachers ?? [];
    await service.change<Staged>(await stageKey(service.vault, pen, subject), (before) => {
      const review: Staged = {
        pen,
        subject,
        facts: {
          ...chosen,
          day: chosen.teachers?.every((name) => teachers.includes(name)) ?? true
            ? someNight()
            : null,
          clearText: text === null,
        },
      };
      if (text !== null && text !== published?.body) {
        review.text =
          before?.text?.body === text
            ? before.text
            : { state: "pending", body: text, lang: language(text) };
      }
      return review;
    });
  }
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
  for (const { key } of await listAll(
    service.env.BUCKET,
    await stageFolder(service.vault, pen),
  )) {
    if (isRecord(key)) continue;
    const review = await service.staged<Staged>(key);
    if (review) waiting.set(review.value.subject, review.value);
  }
  const reviews = [];
  for (const subject of record.subjects) {
    const next = waiting.get(subject);
    const now = await stored(service, pen, subject);
    if (next?.remove || (!next && !now)) continue;
    const facts = next?.facts ?? now;
    reviews.push({
      subject,
      tags: facts?.tags ?? [],
      aiTags: (now?.aiTags ?? []).filter(
        (tag) =>
          !facts?.tags.includes(tag) && !facts?.aiDropped.includes(tag),
      ),
      aiDropped: facts?.aiDropped ?? [],
      year: facts?.year ?? null,
      teachers: facts?.teachers ?? null,
      score: facts?.score ?? null,
      text: next?.text?.body ?? (next?.facts?.clearText ? null : (now?.body ?? null)),
      state: reviewState(next, now),
      reason: next?.text?.reason ?? null,
    });
  }
  return {
    suspendedUntil: banned(record) ? record.ban?.until : null,
    warning: record.warning ?? null,
    reviews,
  };
}

/** The one state of a review as its author sees it: waiting for a person, on
 * its way, or public. Null when its text was returned and it says nothing
 * else, so that none of it is public. */
function reviewState(next?: Staged, now?: Stored): "pending" | "waiting" | "public" | null {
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

/** Ends a pen, for good. One write says it all, and the night does the rest
 * once no request is under way, so that a review sent at the same moment goes
 * too. The bare record stays: its certificate, which still verifies, registers
 * the pen no more. */
export async function close(service: Service, pen: string, bytes: Bytes): Promise<void> {
  const { keepReviews } = object(bytes);
  await changePen(service, pen, (record) => ({
    ...registered(record),
    closed: true,
    erase: keepReviews !== true,
  }));
}
