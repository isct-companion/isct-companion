import { createRemoteJWKSet, jwtVerify } from "jose";
import { encode, json, object, Refusal, sha256, utf8, type Bytes } from "../../shared/bytes.ts";
import { day } from "../../shared/calendar.ts";
import { forgetTags, process } from "./ai.ts";
import { someNight, stageKey, type Staged } from "./authoring.ts";
import { catalog } from "./catalog.ts";
import type { Env } from "./env.ts";
import { BROKEN_NIGHT } from "./nightly.ts";
import { changePen, isRecord, loadPen } from "./pens.ts";
import { isReason } from "./reading.ts";
import { ALARM } from "./registration.ts";
import type { Service } from "./service.ts";
import { blob, listAll } from "./vault.ts";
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

/** Suspends a pen for `days` (0 warns only) for `reason`. No suspension is
 * without end: an account may replace its pen once a year. */
async function suspend(
  service: Service,
  pen: string,
  reason: string,
  days: number,
): Promise<void> {
  await changePen(service, pen, (record) => {
    if (!record) throw new Refusal(404, "not-found");
    return {
      ...record,
      warning: reason,
      strikes: record.strikes + (SERIOUS.includes(reason) ? 1 : 0),
      ban: days === 0 ? record.ban : { until: day(days), reason },
    };
  });
}

/** What a decision names, so that it never falls on words its author has
 * changed since the page showed them. */
const fingerprint = async (text: string): Promise<string> => encode(await sha256(utf8(text)));

const suspension = (value: unknown): number | undefined =>
  Number.isInteger(value) && (value as number) >= 0 ? (value as number) : undefined;

async function queue(service: Service): Promise<Record<string, unknown>> {
  const { env } = service;
  const { subjects } = await catalog(env);
  const texts = [];
  const teachers = [];
  for (const { key } of await listAll(env.BUCKET, "stage/")) {
    if (isRecord(key)) continue;
    const review = (await service.staged<Staged>(key))?.value;
    if (!review) continue;
    const subject = { id: review.subject, ...subjects[review.subject] };
    if (review.text?.state === "pending") {
      const record = await loadPen(service, review.pen);
      texts.push({
        key,
        subject,
        tags: review.facts?.tags ?? [],
        text: review.text,
        hash: await fingerprint(review.text.body),
        strikes: record?.strikes ?? 0,
      });
    }
    if (review.facts && review.facts.day === null) {
      teachers.push({ key, subject, teachers: review.facts.teachers });
    }
  }
  // A text held back waits for a decision too, reported or not.
  const { results: hidden } = await env.DB.prepare(
    "SELECT id FROM review WHERE state = 'hidden' AND body IS NOT NULL",
  ).all<{ id: string }>();
  const reported = new Map<string, Record<string, number>>(hidden.map(({ id }) => [id, {}]));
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
  return {
    texts,
    teachers,
    reports,
    alarm: await note(env, ALARM),
    brokenNight: await note(env, BROKEN_NIGHT),
  };
}

const note = async (env: Env, key: string): Promise<string | null> =>
  (await (await env.BUCKET.get(key))?.text()) ?? null;

async function decide(
  service: Service,
  key: string,
  change: (review: Staged) => Staged | Promise<Staged>,
): Promise<Staged> {
  if (!key.startsWith("stage/") || isRecord(key)) throw new Refusal(400, "invalid-request");
  return service.change<Staged>(key, (review) => {
    if (!review) throw new Refusal(404, "not-found");
    return change(review);
  });
}

async function act(service: Service, path: string, bytes: Bytes): Promise<unknown> {
  const { env, vault } = service;
  const request = object(bytes);
  switch (path) {
    case "/api/text": {
      // Approve a waiting text, or send it back with a fixed reason.
      const { approve, reason, hash } = request;
      if (approve !== true && !isReason(reason)) throw new Refusal(400, "invalid-request");
      const { pen } = await decide(service, String(request.key), async (review) => {
        const { text } = review;
        if (!text || text.state !== "pending" || (await fingerprint(text.body)) !== hash) {
          throw new Refusal(409, "changed");
        }
        return {
          ...review,
          text: isReason(reason) && approve !== true
            ? { ...text, state: "returned", reason }
            : { ...text, state: "approved", day: someNight() },
        };
      });
      const days = suspension(request.suspend);
      if (approve !== true && isReason(reason) && days !== undefined) {
        await suspend(service, pen, reason, days);
      }
      return {};
    }
    case "/api/teachers":
      // A teacher the catalog does not know: keep the name or drop it.
      await decide(service, String(request.key), (review) => {
        const names = JSON.stringify(review.facts?.teachers);
        if (!review.facts || names !== JSON.stringify(request.teachers)) {
          throw new Refusal(409, "changed");
        }
        return {
          ...review,
          facts: {
            ...review.facts,
            teachers: request.keep === true ? review.facts.teachers : null,
            day: someNight(),
          },
        };
      });
      return {};
    case "/api/public": {
      // A public review: hold its text back at once, show it again, or take
      // the text down and send it back to its author.
      const row = await env.DB.prepare("SELECT subject, lang, body, pen_enc FROM review WHERE id = ?1")
        .bind(String(request.id))
        .first<{ subject: string; lang: string; body: string | null; pen_enc: unknown }>();
      // Another text of its author has another id.
      if (!row) throw new Refusal(409, "changed");
      const action = request.action;
      if (action === "hide" || action === "show") {
        service.inTime();
        await env.DB.prepare("UPDATE review SET state = ?2 WHERE id = ?1")
          .bind(String(request.id), action === "hide" ? "hidden" : "public")
          .run();
      } else if (action === "remove" && isReason(request.reason) && row.body !== null) {
        const pen = await vault.open<string>("pen", blob(row.pen_enc));
        const { lang, body, subject } = row;
        const reason = request.reason;
        await service.change<Staged>(await stageKey(vault, pen, subject), (review) =>
          // What its author sent since then, or a deletion, stands.
          (review?.text && review.text.body !== body) || review?.remove
            ? review
            : { ...(review ?? { pen, subject }), text: { state: "returned", body, lang, reason } },
        );
        service.inTime();
        await env.DB.prepare(
          "UPDATE review SET state = 'public', body = NULL, lang = NULL, ai_tags = NULL WHERE id = ?1",
        )
          .bind(String(request.id))
          .run();
        const days = suspension(request.suspend);
        if (days !== undefined) await suspend(service, pen, reason, days);
      } else {
        throw new Refusal(400, "invalid-request");
      }
      // Hidden, it is not decided yet: what it was reported for stays with it.
      if (action !== "hide") {
        for (const { key } of await listAll(env.BUCKET, `reports/${String(request.id)}/`)) {
          await env.BUCKET.delete(key);
        }
      }
      return {};
    }
    case "/api/ai":
      if (request.again === true) await forgetTags(env);
      return { left: await process(env, PER_CALL) };
    default:
      throw new Refusal(404, "not-found");
  }
}

export async function moderate(request: Request, service: Service): Promise<Response> {
  const { env } = service;
  await moderator(request, env);
  const url = new URL(request.url);
  if (request.method === "GET" && url.pathname === "/") {
    return new Response(page, {
      headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
    });
  }
  if (request.method === "GET" && url.pathname === "/api/queue") {
    return json(await queue(service));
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
    // Another site can make a moderator's browser send the Access cookie, but
    // neither this origin nor a JSON body.
    if (
      request.headers.get("origin") !== url.origin ||
      request.headers.get("content-type") !== "application/json"
    ) {
      throw new Refusal(403, "forbidden");
    }
    await service.writes();
    return json(await act(service, url.pathname, new Uint8Array(await request.arrayBuffer())));
  }
  throw new Refusal(404, "not-found");
}
