import {
  decode,
  encode,
  object,
  Refusal,
  same,
  utf8,
  type Bytes,
} from "../../shared/bytes.ts";
import { day } from "../../shared/calendar.ts";
import type { Env } from "./env.ts";
import { registeredPen } from "./pens.ts";
import type { Vault } from "./vault.ts";

/** Subjects whose texts one pen may read a day. */
export const READS_PER_DAY = 30;
/** This many within ten minutes is put before the moderators. */
const FAST_READS = 20;
const FAST_SECONDS = 600;

export const FILE = "public/reviews.json";

interface Pass {
  day: string;
  /** Names the day's count. It tells nothing about the pen without the key,
   * and is another one tomorrow. */
  id: string;
  limit: number;
}

export interface Reads {
  count: number;
  first: number;
  fast: boolean;
}

export const readsName = async (
  vault: Vault,
  date: string,
  pen: string,
): Promise<string> => encode(await vault.name("reads", date, pen));

export async function issuePass(
  env: Env,
  vault: Vault,
  pen: string,
): Promise<Record<string, unknown>> {
  const record = await registeredPen(env, vault, pen);
  const limit = record.reading?.limit ?? READS_PER_DAY;
  if (limit === 0) throw new Refusal(403, "reading-stopped");
  const today = day();
  const pass: Pass = { day: today, id: await readsName(vault, today, pen), limit };
  const payload = encode(utf8(JSON.stringify(pass)));
  const mac = encode(await vault.name("pass", payload));
  return { pass: `${payload}.${mac}`, day: today, limit };
}

export async function checkPass(request: Request, vault: Vault): Promise<Pass> {
  const refused = new Refusal(401, "pass");
  const [payload, mac] = (request.headers.get("x-pass") ?? "").split(".");
  if (!payload || !mac) throw refused;
  let pass: Pass;
  let given: Bytes;
  try {
    given = decode(mac);
    pass = object(decode(payload)) as unknown as Pass;
  } catch {
    throw refused;
  }
  if (!same(given, await vault.name("pass", payload)) || pass.day !== day()) {
    throw refused;
  }
  return pass;
}

/** The whole tag file. The app keeps it, so looking a course up asks the
 * server nothing. */
export async function file(request: Request, env: Env): Promise<Response> {
  const stored = await env.BUCKET.get(FILE, { onlyIf: request.headers });
  if (!stored) throw new Refusal(503, "unavailable");
  const headers = new Headers({
    "content-type": "application/json",
    "cache-control": "no-store",
    etag: stored.httpEtag,
  });
  return "body" in stored
    ? new Response(stored.body as ReadableStream, { headers })
    : new Response(null, { status: 304, headers });
}

export async function texts(
  env: Env,
  pass: Pass,
  subject: string,
): Promise<Record<string, unknown>> {
  await count(env, pass);
  const { results } = await env.DB.prepare(
    "SELECT id, lang, body, body_tr FROM review WHERE subject = ?1 AND state = 'public' AND body IS NOT NULL ORDER BY id",
  )
    .bind(subject)
    .all<{ id: string; lang: string; body: string; body_tr: string | null }>();
  return {
    texts: results.map(({ id, lang, body, body_tr }) => ({
      id,
      lang,
      body,
      translations: body_tr ? JSON.parse(body_tr) : {},
    })),
  };
}

/** Counts one read. Which subject it was is stored nowhere. */
async function count(env: Env, pass: Pass): Promise<void> {
  const key = `reads/${pass.day}/${pass.id}`;
  for (let attempt = 0; attempt < 5; attempt += 1) {
    const stored = await env.BUCKET.get(key);
    const now = Math.floor(Date.now() / 1000);
    const before: Reads = stored
      ? await stored.json<Reads>()
      : { count: 0, first: now, fast: false };
    if (before.count >= pass.limit) throw new Refusal(429, "daily-limit");
    const reads: Reads = {
      count: before.count + 1,
      first: before.first,
      fast:
        before.fast ||
        (before.count + 1 >= FAST_READS && now - before.first < FAST_SECONDS),
    };
    const saved = await env.BUCKET.put(key, JSON.stringify(reads), {
      onlyIf: stored ? { etagMatches: stored.etag } : { etagDoesNotMatch: "*" },
    });
    if (saved) return;
  }
  throw new Refusal(503, "unavailable");
}

const REPORT_REASONS = [
  "attack",
  "vulgar",
  "discrimination",
  "privacy",
  "off-topic",
  "exam-answers",
  "advertising",
];
export const isReason = (value: unknown): value is string =>
  REPORT_REASONS.includes(value as string);

/** One report per review, reader and day. */
export async function report(
  env: Env,
  vault: Vault,
  pass: Pass,
  bytes: Bytes,
): Promise<void> {
  const { id, reason } = object(bytes);
  if (typeof id !== "string" || !/^[\w-]{22}$/.test(id) || !isReason(reason)) {
    throw new Refusal(400, "invalid-request");
  }
  const reader = encode(await vault.name("reads", "report", pass.id, id));
  await env.BUCKET.put(
    `reports/${id}/${reader}`,
    JSON.stringify({ reason, day: pass.day }),
  );
}
