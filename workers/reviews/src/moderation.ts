import { createRemoteJWKSet, jwtVerify } from "jose";
import { json, object, Refusal, type Bytes } from "../../shared/bytes.ts";
import { day } from "../../shared/calendar.ts";
import { forgetTags, process } from "./ai.ts";
import { someNight, stage, stageKey, type Staged } from "./authoring.ts";
import { catalog } from "./catalog.ts";
import type { Env } from "./env.ts";
import { ALARM, READERS, type Reader } from "./nightly.ts";
import { isRecord, loadPen, savePen } from "./pens.ts";
import { isReason } from "./reading.ts";
import { blob, listAll, type Vault } from "./vault.ts";
import page from "./moderation.html";

/** Reasons that count towards a longer suspension; the others are fixed by
 * editing the text. */
const SERIOUS = ["attack", "discrimination", "privacy", "advertising"];
/** Texts the model handles per click; the page clicks again until none are
 * left. */
const PER_CALL = 10;

/** Only people the Access application lets in reach this host. */
async function moderator(request: Request, env: Env): Promise<void> {
  const token = request.headers.get("cf-access-jwt-assertion");
  if (!token || !env.ACCESS_ISSUER || !env.ACCESS_AUDIENCE) {
    throw new Refusal(403, "forbidden");
  }
  try {
    await jwtVerify(
      token,
      createRemoteJWKSet(new URL(`${env.ACCESS_ISSUER}/cdn-cgi/access/certs`)),
      { issuer: env.ACCESS_ISSUER, audience: env.ACCESS_AUDIENCE },
    );
  } catch {
    throw new Refusal(403, "forbidden");
  }
}

/** Suspends a pen for `days` (0 warns only, null never ends) for `reason`. */
async function suspend(
  env: Env,
  vault: Vault,
  pen: string,
  reason: string,
  days: number | null,
): Promise<void> {
  const record = await loadPen(env, vault, pen);
  if (!record) return;
  record.warning = reason;
  if (SERIOUS.includes(reason)) record.strikes += 1;
  if (days !== 0) record.ban = { until: days === null ? null : day(days), reason };
  await savePen(env, vault, record);
}

const suspension = (value: unknown): number | null | undefined =>
  value === null || (Number.isInteger(value) && (value as number) >= 0)
    ? (value as number | null)
    : undefined;

async function queue(env: Env, vault: Vault): Promise<Record<string, unknown>> {
  const { subjects } = await catalog(env);
  const texts = [];
  const teachers = [];
  for (const { key } of await listAll(env.BUCKET, "stage/")) {
    if (isRecord(key)) continue;
    const found = await env.BUCKET.get(key);
    if (!found) continue;
    const review = await vault.open<Staged>("stage", new Uint8Array(await found.arrayBuffer()));
    const subject = { id: review.subject, ...subjects[review.subject] };
    if (review.text?.state === "pending") {
      const record = await loadPen(env, vault, review.pen);
      texts.push({ key, subject, tags: review.facts?.tags ?? [], text: review.text, strikes: record?.strikes ?? 0 });
    }
    if (review.facts && review.facts.day === null) {
      teachers.push({ key, subject, teachers: review.facts.teachers });
    }
  }
  const reported = new Map<string, Record<string, number>>();
  for (const { key } of await listAll(env.BUCKET, "reports/")) {
    const [, id] = key.split("/");
    const found = await env.BUCKET.get(key);
    if (!id || !found) continue;
    const { reason } = await found.json<{ reason: string }>();
    const counts = reported.get(id) ?? {};
    counts[reason] = (counts[reason] ?? 0) + 1;
    reported.set(id, counts);
  }
  const reports = [];
  for (const [id, reasons] of reported) {
    const row = await env.DB.prepare("SELECT subject, state, body FROM review WHERE id = ?1")
      .bind(id)
      .first<{ subject: string; state: string; body: string | null }>();
    if (row) reports.push({ id, reasons, ...row });
  }
  const readers = await env.BUCKET.get(READERS);
  const list: Reader[] = readers
    ? await vault.open("readers", new Uint8Array(await readers.arrayBuffer()))
    : [];
  const sealed = [];
  for (const reader of list) {
    const record = await loadPen(env, vault, reader.pen);
    sealed.push({
      ref: await sealRef(vault, reader.pen),
      fullDays: reader.fullDays,
      fast: reader.fast,
      limit: record?.reading?.limit ?? null,
    });
  }
  return {
    texts,
    teachers,
    reports,
    readers: sealed,
    alarm: await (await env.BUCKET.get(ALARM))?.text() ?? null,
  };
}

/** A pen as the page may hold it: sealed, so the page never shows it. */
const sealRef = async (vault: Vault, pen: string): Promise<string> =>
  btoa(String.fromCharCode(...(await vault.seal("pen", pen))));
const openRef = (vault: Vault, ref: string): Promise<string> =>
  vault.open("pen", Uint8Array.from(atob(ref), (char) => char.charCodeAt(0)));

async function stagedAt(env: Env, vault: Vault, key: string): Promise<Staged> {
  if (!key.startsWith("stage/") || isRecord(key)) throw new Refusal(400, "invalid-request");
  const found = await env.BUCKET.get(key);
  if (!found) throw new Refusal(404, "not-found");
  return vault.open("stage", new Uint8Array(await found.arrayBuffer()));
}

async function act(env: Env, vault: Vault, path: string, bytes: Bytes): Promise<unknown> {
  const request = object(bytes);
  switch (path) {
    case "/api/text": {
      // Approve a waiting text, or send it back with a fixed reason.
      const review = await stagedAt(env, vault, String(request.key));
      if (!review.text) throw new Refusal(404, "not-found");
      if (request.approve === true) {
        review.text = { ...review.text, state: "approved", day: someNight() };
      } else {
        if (!isReason(request.reason)) throw new Refusal(400, "invalid-request");
        review.text = { ...review.text, state: "returned", reason: request.reason };
        const days = suspension(request.suspend);
        if (days !== undefined) await suspend(env, vault, review.pen, request.reason, days);
      }
      await stage(env, vault, review);
      return {};
    }
    case "/api/teachers": {
      // A teacher the catalog does not know: keep the name or drop it.
      const review = await stagedAt(env, vault, String(request.key));
      if (!review.facts) throw new Refusal(404, "not-found");
      review.facts = {
        ...review.facts,
        teachers: request.keep === true ? review.facts.teachers : null,
        day: someNight(),
      };
      await stage(env, vault, review);
      return {};
    }
    case "/api/public": {
      // A public review: hold its text back at once, show it again, or take
      // the text down and send it back to its author.
      const row = await env.DB.prepare("SELECT subject, lang, body, pen_enc FROM review WHERE id = ?1")
        .bind(String(request.id))
        .first<{ subject: string; lang: string; body: string | null; pen_enc: unknown }>();
      if (!row) throw new Refusal(404, "not-found");
      const action = request.action;
      if (action === "hide" || action === "show") {
        await env.DB.prepare("UPDATE review SET state = ?2 WHERE id = ?1")
          .bind(String(request.id), action === "hide" ? "hidden" : "public")
          .run();
      } else if (action === "remove" && isReason(request.reason) && row.body !== null) {
        const pen = await vault.open<string>("pen", blob(row.pen_enc));
        const key = await stageKey(vault, pen, row.subject);
        const waiting = await env.BUCKET.get(key);
        const review: Staged = waiting
          ? await vault.open("stage", new Uint8Array(await waiting.arrayBuffer()))
          : { pen, subject: row.subject };
        review.text = { state: "returned", body: row.body, lang: row.lang, reason: request.reason };
        await stage(env, vault, review);
        await env.DB.prepare(
          "UPDATE review SET state = 'public', body = NULL, lang = NULL, body_tr = NULL, ai_tags = NULL WHERE id = ?1",
        )
          .bind(String(request.id))
          .run();
        const days = suspension(request.suspend);
        if (days !== undefined) await suspend(env, vault, pen, request.reason, days);
      } else {
        throw new Refusal(400, "invalid-request");
      }
      for (const { key } of await listAll(env.BUCKET, `reports/${String(request.id)}/`)) {
        await env.BUCKET.delete(key);
      }
      return {};
    }
    case "/api/reader": {
      // Warn a heavy reader, change its daily reads (0 stops them), or both.
      const pen = await openRef(vault, String(request.ref));
      const record = await loadPen(env, vault, pen);
      if (!record) throw new Refusal(404, "not-found");
      if (typeof request.warning === "string") record.warning = request.warning;
      if (Number.isInteger(request.limit)) record.reading = { limit: request.limit as number };
      await savePen(env, vault, record);
      return {};
    }
    case "/api/ai":
      if (request.again === true) await forgetTags(env);
      return { left: await process(env, true, PER_CALL) };
    default:
      throw new Refusal(404, "not-found");
  }
}

export async function moderate(request: Request, env: Env, vault: Vault): Promise<Response> {
  await moderator(request, env);
  const url = new URL(request.url);
  if (request.method === "GET" && url.pathname === "/") {
    return new Response(page, {
      headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
    });
  }
  if (request.method === "GET" && url.pathname === "/api/queue") {
    return json(await queue(env, vault));
  }
  if (request.method === "GET" && url.pathname === "/api/texts") {
    const { results } = await env.DB.prepare(
      "SELECT id, state, body FROM review WHERE subject = ?1 AND body IS NOT NULL",
    )
      .bind(url.searchParams.get("subject") ?? "")
      .all();
    return json({ texts: results });
  }
  if (request.method === "POST") {
    return json(await act(env, vault, url.pathname, new Uint8Array(await request.arrayBuffer())));
  }
  throw new Refusal(404, "not-found");
}
