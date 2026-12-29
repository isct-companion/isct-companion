import { createRemoteJWKSet, jwtVerify } from "jose";
import { decode, encode, json, object, Refusal, sha256, utf8, type Bytes } from "../../shared/bytes.ts";
import { day } from "../../shared/calendar.ts";
import { conflictsIn, process } from "./ai.ts";
import {
  opened,
  someNight,
  stageKey,
  stored,
  type Facts,
  type Staged,
  type Stored,
} from "./authoring.ts";
import { catalog } from "./catalog.ts";
import type { Env } from "./env.ts";
import { BROKEN_NIGHT } from "./nightly.ts";
import { banned, changePen, isRecord, loadPen } from "./pens.ts";
import { isReason } from "./reading.ts";
import { ALARM } from "./registration.ts";
import type { Service } from "./service.ts";
import { counted, without } from "./tags.ts";
import { blob, listAll, shuffle } from "./vault.ts";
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

/** How long the app shows a warning. */
const WARNING_DAYS = 30;

/** Suspends a pen for `days` (0 warns only) for `reason`. No suspension is
 * without end: an account may replace its pen once. One at a time: a pen under
 * suspension stays as it is, and the answer says until when. */
async function suspend(
  service: Service,
  pen: string,
  reason: string,
  days: number,
): Promise<{ suspendedUntil?: string }> {
  let suspendedUntil: string | undefined;
  await changePen(service, pen, (record) => {
    if (!record) throw new Refusal(404, "not-found");
    suspendedUntil = banned(record) ? record.ban?.until : undefined;
    if (suspendedUntil) return record;
    return {
      ...record,
      warning: { until: day(Math.max(days, WARNING_DAYS)), reason },
      strikes: record.strikes + (SERIOUS.includes(reason) ? 1 : 0),
      ban: days === 0 ? undefined : { until: day(days), reason },
    };
  });
  return { suspendedUntil };
}

/** Takes back a suspension that was wrong, with the warning and the strike
 * that came with it. `code` is what the app shows its author. */
async function lift(service: Service, code: unknown): Promise<void> {
  let named: { pen: string; until: string };
  try {
    named = await service.vault.open("suspension", decode(String(code).trim()));
  } catch {
    throw new Refusal(400, "invalid-request");
  }
  await changePen(service, named.pen, (record) => {
    // An earlier suspension's code does not lift a later one.
    if (record?.ban?.until !== named.until) throw new Refusal(409, "changed");
    const { ban, warning: _, ...rest } = record;
    const strikes = rest.strikes - (SERIOUS.includes(ban.reason) ? 1 : 0);
    return { ...rest, strikes: Math.max(0, strikes) };
  });
}

/** What a decision names, so that it never falls on words its author has
 * changed since the page showed them. */
const fingerprint = async (text: string): Promise<string> => encode(await sha256(utf8(text)));

/** The author's tags beside a waiting text: they may be public before it. */
const tagsBeside = async (
  service: Service,
  { pen, subject, facts }: Staged,
): Promise<string[]> =>
  (facts ?? (await stored(service, pen, subject)))?.tags ?? [];

/** The waiting text a moderator was shown, unless it changed since. */
async function waitingText(
  review: Staged,
  hash: unknown,
): Promise<NonNullable<Staged["text"]>> {
  const { text } = review;
  if (
    !text ||
    text.state !== "pending" ||
    (await fingerprint(text.body)) !== hash
  ) {
    throw new Refusal(409, "changed");
  }
  return text;
}

const takenOff = (
  { tags, removed }: Facts,
  tag: string,
): Pick<Facts, "tags" | "removed"> => {
  const left = without(tags, tag);
  const gone = tags.filter((other) => !left.includes(other));
  return { tags: left, removed: [...new Set([...removed, tag, ...gone])] };
};

/** Takes a tag off a public review, its author's or the model's. */
async function takeOffPublic(service: Service, row: Stored | undefined, tag: string) {
  if (!row) return;
  const { tags, removed } = takenOff(row, tag);
  service.inTime();
  await service.env.DB.prepare(
    `UPDATE review SET tags = ?2, removed = ?3,
       ai_tags = CASE WHEN ai_tags IS NULL THEN NULL ELSE ?4 END WHERE id = ?1`,
  )
    .bind(
      row.id,
      JSON.stringify(tags),
      JSON.stringify(removed),
      JSON.stringify(row.aiTags.filter((other) => other !== tag)),
    )
    .run();
}

/** The pen of a public review, unless it was closed: no one is left to send
 * anything back to. */
async function author(service: Service, sealed: unknown): Promise<string | undefined> {
  if (sealed === null) return undefined;
  const pen = await service.vault.open<string>("pen", blob(sealed));
  return (await loadPen(service, pen))?.closed ? undefined : pen;
}

const suspension = (value: unknown): number | undefined =>
  Number.isInteger(value) && (value as number) >= 0 ? (value as number) : undefined;

interface PublicRow {
  subject: string;
  state: string;
  body: string | null;
  tags: string;
  ai_tags: string | null;
  ai_dropped: string;
}

/** A public review as the page shows it. */
const shown = ({
  tags,
  ai_tags,
  ai_dropped,
  ...row
}: PublicRow & { id: string }) => {
  const chosen: string[] = JSON.parse(tags);
  return {
    ...row,
    tags: chosen,
    aiTags: counted(
      JSON.parse(ai_tags ?? "[]"),
      chosen,
      JSON.parse(ai_dropped),
    ),
  };
};

/** A waiting review as the page names it: another name each time, since the
 * key itself is the same folder for all that one pen sent. */
const reference = async ({ vault }: Service, key: string): Promise<string> =>
  encode(await vault.seal("key", key));
const referred = ({ vault }: Service, name: unknown): Promise<string> =>
  vault.open<string>("key", decode(String(name)));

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
    if (review.text?.state !== "pending" && review.facts?.day !== null) continue;
    const record = await loadPen(service, review.pen);
    // What it still has waiting goes tonight.
    if (record?.closed) continue;
    if (review.text?.state === "pending") {
      const tags = await tagsBeside(service, review);
      const checked = review.text.checked;
      texts.push({
        key: await reference(service, key),
        subject,
        tags,
        conflicts: tags.every((tag) => checked?.tags.includes(tag))
          ? (checked?.conflicts ?? []).filter(({ id }) => tags.includes(id))
          : null,
        text: review.text,
        hash: await fingerprint(review.text.body),
        strikes: record?.strikes ?? 0,
      });
    }
    if (review.facts && review.facts.day === null) {
      teachers.push({
        key: await reference(service, key),
        subject,
        teachers: review.facts.teachers,
      });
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
    const row = await env.DB.prepare(
      "SELECT subject, state, body, tags, ai_tags, ai_dropped FROM review WHERE id = ?1",
    )
      .bind(id)
      .first<PublicRow>();
    if (row) reports.push({ reasons, ...shown({ id, ...row }) });
  }
  // Listed by key, an author's reviews would stand together.
  return {
    texts: shuffle(texts),
    teachers: shuffle(teachers),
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
      if (approve !== true && !isReason(reason))
        throw new Refusal(400, "invalid-request");
      const { pen } = await decide(
        service,
        await referred(service, request.key),
        async (review) => {
          const text = await waitingText(review, hash);
          return {
            ...review,
            text:
              isReason(reason) && approve !== true
                ? { ...text, state: "returned", reason }
                : { ...text, state: "approved", day: someNight() },
          };
        },
      );
      const days = suspension(request.suspend);
      if (approve !== true && isReason(reason) && days !== undefined) {
        return suspend(service, pen, reason, days);
      }
      return {};
    }
    case "/api/check": {
      // Whether a waiting text contradicts its author's tags.
      const key = await referred(service, request.key);
      const waiting = (await service.staged<Staged>(key))?.value;
      if (!waiting) throw new Refusal(409, "changed");
      const { body } = await waitingText(waiting, request.hash);
      const tags = await tagsBeside(service, waiting);
      const conflicts = await conflictsIn(env, body, tags);
      await decide(service, key, async (review) => ({
        ...review,
        text: {
          ...(await waitingText(review, request.hash)),
          checked: { tags, conflicts },
        },
      }));
      return { conflicts };
    }
    case "/api/tag": {
      // Take a tag off beside its text. The text is decided on its own.
      const tag = String(request.tag);
      if (request.key !== undefined) {
        const { pen, subject } = await decide(
          service,
          await referred(service, request.key),
          async (review) => {
            await waitingText(review, request.hash);
            const { facts } = review;
            return facts
              ? { ...review, facts: { ...facts, ...takenOff(facts, tag) } }
              : review;
          },
        );
        await takeOffPublic(service, await stored(service, pen, subject), tag);
        return {};
      }
      const row = await env.DB.prepare(
        "SELECT * FROM review WHERE id = ?1 AND body IS NOT NULL",
      )
        .bind(String(request.id))
        .first<Record<string, unknown>>();
      if (!row) throw new Refusal(409, "changed");
      const review = await opened(vault, row);
      const pen = await author(service, row.pen_enc);
      if (!pen) {
        await takeOffPublic(service, review, tag);
        return {};
      }
      const key = await stageKey(vault, pen, String(row.subject));
      const next = (await service.staged<Staged>(key))?.value;
      // What its author sent since then beside this same text.
      if (next?.facts && !next.facts.clearText && !next.text) {
        await decide(service, key, (review) =>
          review.facts
            ? {
                ...review,
                facts: { ...review.facts, ...takenOff(review.facts, tag) },
              }
            : review,
        );
      }
      await takeOffPublic(service, review, tag);
      return {};
    }
    case "/api/teachers":
      // A teacher the catalog does not know: keep the name or drop it.
      await decide(service, await referred(service, request.key), (review) => {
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
      let answer = {};
      if (action === "hide" || action === "show") {
        service.inTime();
        await env.DB.prepare("UPDATE review SET state = ?2 WHERE id = ?1")
          .bind(String(request.id), action === "hide" ? "hidden" : "public")
          .run();
      } else if (action === "remove" && isReason(request.reason) && row.body !== null) {
        const pen = await author(service, row.pen_enc);
        const { lang, body, subject } = row;
        const reason = request.reason;
        if (pen) {
          await service.change<Staged>(
            await stageKey(vault, pen, subject),
            (review) =>
              // What its author sent since then, or a deletion, stands.
              (review?.text && review.text.body !== body) ||
              review?.facts?.clearText ||
              review?.remove
                ? review
                : {
                    ...(review ?? { pen, subject }),
                    text: { state: "returned", body, lang, reason },
                  },
          );
        }
        service.inTime();
        await env.DB.prepare(
          "UPDATE review SET state = 'public', body = NULL, lang = NULL, ai_tags = NULL WHERE id = ?1",
        )
          .bind(String(request.id))
          .run();
        const days = suspension(request.suspend);
        if (pen && days !== undefined) answer = await suspend(service, pen, reason, days);
      } else {
        throw new Refusal(400, "invalid-request");
      }
      // Hidden, it is not decided yet: what it was reported for stays with it.
      if (action !== "hide") {
        for (const { key } of await listAll(env.BUCKET, `reports/${String(request.id)}/`)) {
          await env.BUCKET.delete(key);
        }
      }
      return answer;
    }
    case "/api/lift":
      await lift(service, request.code);
      return {};
    case "/api/ai":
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
      "SELECT id, subject, state, body, tags, ai_tags, ai_dropped FROM review WHERE subject = ?1 AND body IS NOT NULL",
    )
      .bind(url.searchParams.get("subject") ?? "")
      .all<PublicRow & { id: string }>();
    return json({ texts: results.map(shown) });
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
