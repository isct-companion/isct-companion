import { day } from "../../shared/calendar.ts";
import type { Staged } from "./authoring.ts";
import { refreshCatalog } from "./catalog.ts";
import type { Env } from "./env.ts";
import { isRecord, newRecord, type PenRecord } from "./pens.ts";
import { publish } from "./publication.ts";
import { FRESH } from "./registration.ts";
import { Service } from "./service.ts";
import { blob, listAll, randomId, shuffle } from "./vault.ts";

/** Rows per statement: two bound values each, under D1's hundred. */
const ROWS = 50;
/** Keys one R2 call deletes. */
const KEYS = 1000;
/** The day of a night that did not finish, and why where it could still say so.
 * The next one that finishes takes it away; the moderation page shows it. */
export const BROKEN_NIGHT = "admin/broken-night";

/** The night's one pass. Everything that waited for tonight reaches the
 * database together, in random order, and every pen row is written again,
 * changed or not, so that the database's history shows nothing of who did
 * what today. What waited goes only once the database has all of it: a night
 * that breaks off is done again by the next. */
export async function night(env: Env): Promise<void> {
  await env.BUCKET.put(BROKEN_NIGHT, `${day()}: it was cut short`);
  try {
    await work(env);
  } catch (error) {
    await env.BUCKET.put(BROKEN_NIGHT, `${day()}: ${error}`);
    throw error;
  }
  await env.BUCKET.delete(BROKEN_NIGHT);
}

async function work(env: Env): Promise<void> {
  const service = await Service.open(env);
  try {
    await refreshCatalog(env);
  } catch {
    // Yesterday's copy still answers; the next night tries again.
  }
  await service.alone(async () => {
    const { statements, done, settled, kept, records } = await reviewsDue(service, day());
    for (let at = 0; at < statements.length; at += ROWS) {
      await env.DB.batch(statements.slice(at, at + ROWS));
    }
    // Before their rows: counted twice, pens would outnumber certificates.
    await drop(env, await keysIn(env, FRESH));
    await rewritePens(service, records);
    // All that stays is written again, changed or not: an object keeps the time
    // of its last write.
    for (const [key, rest] of kept) {
      await env.BUCKET.put(key, await service.vault.seal("stage", rest, true));
    }
    await drop(env, done);
    await drop(env, settled);
    await dropReports(env);
  });
  const today = day();
  const reads = await keysIn(env, "reads/");
  await drop(env, reads.filter((key) => key.slice(6, 16) < today));
  await publish(service);
}

const keysIn = async (env: Env, prefix: string): Promise<string[]> =>
  (await listAll(env.BUCKET, prefix)).map(({ key }) => key);

async function drop(env: Env, keys: string[]): Promise<void> {
  for (let at = 0; at < keys.length; at += KEYS) {
    await env.BUCKET.delete(keys.slice(at, at + KEYS));
  }
}

/** Reports of a text that is gone, or that its author replaced. */
async function dropReports(env: Env): Promise<void> {
  const { results } = await env.DB.prepare("SELECT id FROM review WHERE body IS NOT NULL").all<{
    id: string;
  }>();
  const texts = new Set(results.map(({ id }) => id));
  const reports = await keysIn(env, "reports/");
  await drop(env, reports.filter((key) => !texts.has(key.split("/")[1]!)));
}

/** The writes of what is due tonight, the staged objects that are then done
 * with, and what stays of the others: a text still waiting for a person. */
async function reviewsDue(service: Service, today: string) {
  const { env, vault } = service;
  const statements: D1PreparedStatement[] = [];
  const done: string[] = [];
  // Deleted last: they say what a broken-off night still has to do.
  const settled: string[] = [];
  const kept = new Map<string, Staged>();
  const records = new Map<string, PenRecord>();
  /** What each pen closed today wrote. */
  const closed = new Map<string, Set<string>>();
  const forget = async (pen: string, subject: string) => {
    const name = await vault.name("review", pen, subject);
    statements.push(env.DB.prepare("DELETE FROM review WHERE key = ?1").bind(name));
  };
  const staged = await keysIn(env, "stage/");
  // Records first: they say which pens take back all that waits.
  for (const key of staged.filter(isRecord)) {
    const record = (await service.staged<PenRecord>(key))?.value;
    if (!record) continue;
    const { pen, certificate, subjects } = record;
    if (record.closed) closed.set(pen, new Set(subjects));
    // Of a closed pen only that stays.
    records.set(pen, record.closed ? { ...newRecord(pen, certificate), closed: true } : record);
    settled.push(key);
  }
  for (const key of staged.filter((name) => !isRecord(name))) {
    const review = (await service.staged<Staged>(key))?.value;
    if (!review) continue;
    // With something still waiting, or a text sent back, all of a closed pen's
    // review goes: what is public is a version its author had moved on from, and
    // could never change.
    if (closed.has(review.pen)) {
      await forget(review.pen, review.subject);
      closed.get(review.pen)?.delete(review.subject);
      done.push(key);
      continue;
    }
    if (review.remove) {
      if (review.remove > today) {
        kept.set(key, review);
        continue;
      }
      await forget(review.pen, review.subject);
      done.push(key);
      continue;
    }
    const name = await vault.name("review", review.pen, review.subject);
    const penSeal = await vault.seal("pen", review.pen);
    const { text, facts } = review;
    // A text never comes out ahead of what was sent with it.
    const textDue =
      text?.state === "approved" && (text.day ?? today) <= today && facts?.day !== null;
    const held = facts?.movesText && text?.state !== "returned";
    const factsDue =
      facts && facts.day !== null && (textDue || (!held && facts.day <= today));
    if (factsDue) {
      statements.push(
        env.DB.prepare(
          `INSERT INTO review (key, id, subject, state, tags, ai_dropped, removed, year, teachers, score, pen_enc)
           VALUES (?1, ?2, ?3, 'public', ?4, ?5, ?11, ?6, ?7, ?8, ?9)
           ON CONFLICT (key) DO UPDATE SET tags = excluded.tags, ai_dropped = excluded.ai_dropped,
             removed = excluded.removed,
             year = excluded.year, teachers = excluded.teachers, score = excluded.score,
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
          (facts.clearText || facts.movesText) && !textDue ? 1 : 0,
          JSON.stringify(facts.removed),
        ),
      );
    }
    if (textDue && text) {
      statements.push(
        env.DB.prepare(
          `INSERT INTO review (key, id, subject, state, tags, ai_dropped, removed, lang, body, pen_enc)
           VALUES (?1, ?2, ?3, 'public', '[]', '[]', '[]', ?4, ?5, ?6)
           ON CONFLICT (key) DO UPDATE SET id = excluded.id, state = 'public', lang = excluded.lang, body = excluded.body,
             ai_tags = NULL
           -- A night done again leaves what a moderator did since.
           WHERE review.body IS NOT excluded.body`,
        ).bind(name, randomId(), review.subject, text.lang, text.body, penSeal),
      );
    }
    const rest: Staged = {
      ...review,
      facts: factsDue ? undefined : facts,
      text: textDue ? undefined : text,
    };
    if (rest.facts || rest.text) kept.set(key, rest);
    else done.push(key);
  }
  // The others stay public and lose what tied them to the pen and each other.
  for (const [pen, subjects] of closed) {
    for (const subject of subjects) {
      statements.push(
        env.DB.prepare("UPDATE review SET key = ?2, pen_enc = NULL WHERE key = ?1").bind(
          await vault.name("review", pen, subject),
          crypto.getRandomValues(new Uint8Array(32)),
        ),
      );
    }
  }
  shuffle(statements);
  return { statements, done, settled, kept, records };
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
