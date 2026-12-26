import { day } from "../../shared/calendar.ts";
import type { Staged } from "./authoring.ts";
import { refreshCatalog } from "./catalog.ts";
import type { Env } from "./env.ts";
import { isRecord, type PenRecord } from "./pens.ts";
import { publish } from "./publication.ts";
import { FRESH, pensBeyondCertificates } from "./registration.ts";
import { Service } from "./service.ts";
import { blob, listAll, randomId, shuffle } from "./vault.ts";

/** Rows per statement: two bound values each, under D1's hundred. */
const ROWS = 50;
/** Keys one R2 call deletes. */
const KEYS = 1000;
export const ALARM = "admin/alarm";

/** The night's one pass. Everything that waited for tonight reaches the
 * database together, in random order, and every pen row is written again,
 * changed or not, so that the database's history shows nothing of who did
 * what today. What waited goes only once the database has all of it: a night
 * that breaks off is done again by the next. */
export async function night(env: Env): Promise<void> {
  const service = await Service.open(env);
  try {
    await refreshCatalog(env);
  } catch {
    // Yesterday's copy still answers; the next night tries again.
  }
  await service.alone(async () => {
    const { statements, done, kept, records } = await reviewsDue(service, day());
    for (let at = 0; at < statements.length; at += ROWS) {
      await env.DB.batch(statements.slice(at, at + ROWS));
    }
    await rewritePens(service, records);
    for (const [key, rest] of kept) {
      await env.BUCKET.put(key, await service.vault.seal("stage", rest, true));
    }
    await drop(env, done);
    await drop(env, await keysIn(env, FRESH));
  });
  const today = day();
  const reads = await keysIn(env, "reads/");
  await drop(env, reads.filter((key) => key.slice(6, 16) < today));
  if (await pensBeyondCertificates(env)) await env.BUCKET.put(ALARM, today);
  await publish(service);
}

const keysIn = async (env: Env, prefix: string): Promise<string[]> =>
  (await listAll(env.BUCKET, prefix)).map(({ key }) => key);

async function drop(env: Env, keys: string[]): Promise<void> {
  for (let at = 0; at < keys.length; at += KEYS) {
    await env.BUCKET.delete(keys.slice(at, at + KEYS));
  }
}

/** The writes of what is due tonight, the staged objects that are then done
 * with, and what stays of the others: a text still waiting for a person. */
async function reviewsDue(service: Service, today: string) {
  const { env, vault } = service;
  const statements: D1PreparedStatement[] = [];
  const done: string[] = [];
  const kept = new Map<string, Staged>();
  const records = new Map<string, PenRecord>();
  for (const { key } of await listAll(env.BUCKET, "stage/")) {
    const found = await service.staged<PenRecord | Staged>(key);
    if (!found) continue;
    if (isRecord(key)) {
      const record = found.value as PenRecord;
      records.set(record.pen, record);
      done.push(key);
      continue;
    }
    const review = found.value as Staged;
    const name = await vault.name("review", review.pen, review.subject);
    const penSeal = await vault.seal("pen", review.pen);
    if (review.remove) {
      if (review.remove > today) continue;
      statements.push(
        env.DB.prepare(
          "UPDATE review SET state = 'deleted', tags = '[]', ai_tags = NULL, ai_dropped = '[]', year = NULL, teachers = NULL, lang = NULL, body = NULL, score = NULL WHERE key = ?1",
        ).bind(name),
      );
      done.push(key);
      continue;
    }
    const text = review.text;
    const textDue = text?.state === "approved" && (text.day ?? today) <= today;
    const facts = review.facts;
    const factsDue = facts && facts.day !== null && (facts.day <= today || textDue);
    if (factsDue) {
      statements.push(
        env.DB.prepare(
          `INSERT INTO review (key, id, subject, state, tags, ai_dropped, year, teachers, score, pen_enc)
           VALUES (?1, ?2, ?3, 'public', ?4, ?5, ?6, ?7, ?8, ?9)
           ON CONFLICT (key) DO UPDATE SET tags = excluded.tags, ai_dropped = excluded.ai_dropped,
             year = excluded.year, teachers = excluded.teachers, score = excluded.score,
             state = CASE review.state WHEN 'deleted' THEN 'public' ELSE review.state END,
             body = CASE WHEN ?10 THEN NULL ELSE review.body END,
             lang = CASE WHEN ?10 THEN NULL ELSE review.lang END,
             ai_tags = CASE WHEN ?10 THEN NULL ELSE review.ai_tags END`,
        ).bind(
          name,
          randomId(),
          review.subject,
          JSON.stringify(facts.tags),
          JSON.stringify(facts.aiDropped),
          facts.year,
          facts.teachers && JSON.stringify(facts.teachers),
          facts.score === null ? null : await vault.seal("score", facts.score),
          penSeal,
          facts.clearText && !textDue ? 1 : 0,
        ),
      );
    }
    if (textDue && text) {
      statements.push(
        env.DB.prepare(
          `INSERT INTO review (key, id, subject, state, tags, ai_dropped, lang, body, pen_enc)
           VALUES (?1, ?2, ?3, 'public', '[]', '[]', ?4, ?5, ?6)
           ON CONFLICT (key) DO UPDATE SET state = 'public', lang = excluded.lang, body = excluded.body,
             ai_tags = NULL`,
        ).bind(name, randomId(), review.subject, text.lang, text.body, penSeal),
      );
    }
    const rest: Staged = {
      ...review,
      facts: factsDue ? undefined : facts,
      text: textDue ? undefined : text,
    };
    if (!rest.facts && !rest.text) {
      done.push(key);
    } else if (factsDue || textDue) {
      kept.set(key, rest);
    }
  }
  shuffle(statements);
  return { statements, done, kept, records };
}

/** Writes every pen row again, with what was staged today. */
async function rewritePens(
  { env, vault }: Service,
  staged: Map<string, PenRecord>,
): Promise<void> {
  const pending = new Map(staged);
  const write = async (records: PenRecord[]) => {
    const rows: Uint8Array[][] = [];
    for (const record of records) {
      rows.push([await vault.name("pen", record.pen), await vault.seal("record", record, true)]);
    }
    for (let at = 0; at < rows.length; at += ROWS) {
      const part = rows.slice(at, at + ROWS);
      await env.DB.prepare(
        `INSERT INTO pen (key, data) VALUES ${part.map((_, index) => `(?${2 * index + 1}, ?${2 * index + 2})`).join(", ")}
         ON CONFLICT (key) DO UPDATE SET data = excluded.data`,
      )
        .bind(...part.flat())
        .run();
    }
  };
  let after = new Uint8Array();
  for (;;) {
    const { results } = await env.DB.prepare(
      "SELECT key, data FROM pen WHERE key > ?1 ORDER BY key LIMIT 500",
    )
      .bind(after)
      .all<{ key: unknown; data: unknown }>();
    if (results.length === 0) break;
    const page: PenRecord[] = [];
    for (const row of results) {
      const stored = await vault.open<PenRecord>("record", blob(row.data));
      page.push(pending.get(stored.pen) ?? stored);
      pending.delete(stored.pen);
    }
    await write(page);
    after = blob(results[results.length - 1]!.key);
  }
  await write([...pending.values()]);
}
