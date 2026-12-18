import { encode, object, Refusal, type Bytes } from "../../shared/bytes.ts";
import { day, semester } from "../../shared/calendar.ts";
import { catalog } from "./catalog.ts";
import type { Env } from "./env.ts";
import {
  banned,
  isRecord,
  registeredPen,
  savePen,
  stageFolder,
  type PenRecord,
} from "./pens.ts";
import { choosable } from "./tags.ts";
import { blob, listAll, randomBelow, type Vault } from "./vault.ts";

export const NEW_PER_SEMESTER = 150;
const TEXT_LIMIT = 500;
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
  state: "public" | "hidden" | "deleted";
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

interface Draft extends Facts {
  subject: string;
  text: string | null;
}

function draft(value: unknown): Draft {
  const refused = new Refusal(400, "invalid-review");
  if (!value || typeof value !== "object") throw refused;
  const { subject, tags, aiDropped, year, teachers, score, text } =
    value as Record<string, unknown>;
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
    !(teachers === null || (strings(teachers, 20) && teachers.length > 0)) ||
    !integer(score, 0, 100) ||
    !(
      text === null ||
      (typeof text === "string" &&
        text.trim() !== "" &&
        [...text].length <= TEXT_LIMIT)
    ) ||
    (tags.length === 0 && score === null && text === null)
  ) {
    throw refused;
  }
  return { subject, tags, aiDropped, year, teachers, score, text } as Draft;
}

/** Japanese has kana, Chinese has only Han; anything else counts as
 * English. */
function language(text: string): string {
  if (/[\p{Script=Hiragana}\p{Script=Katakana}]/u.test(text)) return "ja";
  return /\p{Script=Han}/u.test(text) ? "zh" : "en";
}

async function staged(
  env: Env,
  vault: Vault,
  key: string,
): Promise<Staged | undefined> {
  const found = await env.BUCKET.get(key);
  return found
    ? vault.open("stage", new Uint8Array(await found.arrayBuffer()))
    : undefined;
}

export const stage = async (
  env: Env,
  vault: Vault,
  review: Staged,
): Promise<void> => {
  await env.BUCKET.put(
    await stageKey(vault, review.pen, review.subject),
    await vault.seal("stage", review, true),
  );
};

async function stored(
  env: Env,
  vault: Vault,
  pen: string,
  subject: string,
): Promise<Stored | undefined> {
  const row = await env.DB.prepare("SELECT * FROM review WHERE key = ?1")
    .bind(await vault.name("review", pen, subject))
    .first<Record<string, unknown>>();
  if (!row || row.state === "deleted") return undefined;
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

/** Takes any number of reviews at once; none when one is refused. */
export async function submit(
  env: Env,
  vault: Vault,
  pen: string,
  bytes: Bytes,
): Promise<void> {
  const { reviews } = object(bytes);
  if (
    !Array.isArray(reviews) ||
    reviews.length === 0 ||
    reviews.length > NEW_PER_SEMESTER
  ) {
    throw new Refusal(400, "invalid-review");
  }
  const drafts = reviews.map(draft);
  if (new Set(drafts.map((item) => item.subject)).size !== drafts.length) {
    throw new Refusal(400, "invalid-review");
  }
  const record = await registeredPen(env, vault, pen);
  if (banned(record)) {
    throw new Refusal(403, "suspended", { until: record.ban?.until ?? null });
  }
  const { subjects } = await catalog(env);
  const fresh = drafts.filter((item) => !record.subjects.includes(item.subject));
  if (
    fresh.some(
      ({ subject }) => !subjects[subject] || subjects[subject].mergedInto,
    )
  ) {
    throw new Refusal(400, "unknown-subject");
  }
  const term = semester();
  const used = (record.quota[term] ?? 0) + fresh.length;
  if (used > NEW_PER_SEMESTER) throw new Refusal(409, "quota");
  if (fresh.length > 0) {
    // Counted first: a lost connection may cost a place, never gain one.
    await savePen(env, vault, {
      ...record,
      quota: { [term]: used },
      subjects: [...record.subjects, ...fresh.map((item) => item.subject)],
    });
  }
  for (const { text, ...facts } of drafts) {
    const { subject, ...chosen } = facts;
    const before = await staged(env, vault, await stageKey(vault, pen, subject));
    const published = await stored(env, vault, pen, subject);
    const known = subjects[subject]?.teachers ?? [];
    const review: Staged = {
      pen,
      subject,
      facts: {
        ...chosen,
        day: chosen.teachers?.every((name) => known.includes(name)) ?? true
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
    await stage(env, vault, review);
  }
}

export async function remove(
  env: Env,
  vault: Vault,
  pen: string,
  bytes: Bytes,
): Promise<void> {
  const { subject } = object(bytes);
  const record = await registeredPen(env, vault, pen);
  if (typeof subject !== "string" || !record.subjects.includes(subject)) {
    throw new Refusal(404, "not-found");
  }
  await stage(env, vault, { pen, subject, remove: someNight() });
}

/** Everything of one pen: what is public and what is on its way. */
export async function mine(
  env: Env,
  vault: Vault,
  pen: string,
): Promise<Record<string, unknown>> {
  const record = await registeredPen(env, vault, pen);
  const waiting = new Map<string, Staged>();
  for (const { key } of await listAll(
    env.BUCKET,
    await stageFolder(vault, pen),
  )) {
    if (isRecord(key)) continue;
    const review = await staged(env, vault, key);
    if (review) waiting.set(review.subject, review);
  }
  const reviews = [];
  for (const subject of record.subjects) {
    const next = waiting.get(subject);
    const now = await stored(env, vault, pen, subject);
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
      waiting: next?.facts !== undefined,
      textState: textState(next, now),
      reason: next?.text?.reason ?? null,
    });
  }
  return {
    suspendedUntil: banned(record) ? (record.ban?.until ?? "forever") : null,
    warning: record.warning ?? null,
    reviews,
  };
}

function textState(next?: Staged, now?: Stored): string {
  if (next?.text) {
    return next.text.state === "approved" ? "waiting" : next.text.state;
  }
  if (next?.facts?.clearText || !now?.body) return "none";
  return now.state === "hidden" ? "pending" : "public";
}

/** Ends a pen. Its record stays without its reviews, so that the same
 * certificate brings back its suspension and its quota. */
export async function close(
  env: Env,
  vault: Vault,
  pen: string,
  bytes: Bytes,
): Promise<void> {
  const { keepReviews } = object(bytes);
  const record: PenRecord = await registeredPen(env, vault, pen);
  if (keepReviews !== true) {
    for (const subject of record.subjects) {
      await stage(env, vault, { pen, subject, remove: day(1) });
    }
  }
  await savePen(env, vault, { ...record, closed: true });
}
