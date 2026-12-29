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
import { absent, type Service } from "./service.ts";
import type { Vault } from "./vault.ts";

/** Subjects whose texts one pen may read a day. */
const READS_PER_DAY = 30;
/** Texts one pen may report a day. */
const REPORTS_PER_DAY = 20;

export const FILE = "public/reviews.json";

interface Pass {
  day: string;
  /** Names the day's count. It tells nothing about the pen without the key,
   * and is another one tomorrow. */
  id: string;
}

const readsName = async (
  vault: Vault,
  date: string,
  pen: string,
): Promise<string> => encode(await vault.name("reads", date, pen));

export async function issuePass(
  service: Service,
  pen: string,
): Promise<Record<string, unknown>> {
  await registeredPen(service, pen);
  const { vault } = service;
  const today = day();
  const pass: Pass = { day: today, id: await readsName(vault, today, pen) };
  const payload = encode(utf8(JSON.stringify(pass)));
  const mac = encode(await vault.name("pass", payload));
  return { pass: `${payload}.${mac}`, day: today };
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

/** The whole tag file, for whoever holds today's pass. The app keeps it, so
 * looking a course up asks the server nothing. */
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
  const read = await count(env, `${pass.day}/${pass.id}`, READS_PER_DAY, "daily-limit");
  const { results } = await env.DB.prepare(
    "SELECT id, lang, body FROM review WHERE subject = ?1 AND state = 'public' AND body IS NOT NULL ORDER BY id",
  )
    .bind(subject)
    .all<{ id: string; lang: string; body: string }>();
  return { texts: results, readsLeft: READS_PER_DAY - read };
}

/** Counts one read or report of a day, and answers how many that makes. Which
 * subject it was is stored nowhere. */
async function count(env: Env, name: string, limit: number, refusal: string): Promise<number> {
  const key = `reads/${name}`;
  for (let attempt = 0; attempt < 5; attempt += 1) {
    const stored = await env.BUCKET.get(key);
    const read = stored ? Number(await stored.text()) : 0;
    if (read >= limit) throw new Refusal(429, refusal);
    const saved = await env.BUCKET.put(key, String(read + 1), {
      onlyIf: stored ? { etagMatches: stored.etag } : absent(),
    });
    if (saved) return read + 1;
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

/** One report per text, reader and day, of a text that is public. */
export async function report(
  { env, vault }: Service,
  pass: Pass,
  bytes: Bytes,
): Promise<void> {
  const { id, reason } = object(bytes);
  if (typeof id !== "string" || !/^[\w-]{22}$/.test(id) || !isReason(reason)) {
    throw new Refusal(400, "invalid-request");
  }
  const text = await env.DB.prepare(
    "SELECT 1 FROM review WHERE id = ?1 AND state = 'public' AND body IS NOT NULL",
  )
    .bind(id)
    .first();
  if (!text) throw new Refusal(404, "not-found");
  await count(env, `${pass.day}/${pass.id}/reports`, REPORTS_PER_DAY, "report-limit");
  const reader = encode(await vault.name("reads", "report", pass.id, id));
  await env.BUCKET.put(
    `reports/${id}/${reader}`,
    JSON.stringify({ reason, day: pass.day }),
  );
}
