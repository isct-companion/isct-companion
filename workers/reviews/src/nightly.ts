import { day } from "../../shared/calendar.ts";
import { process } from "./ai.ts";
import type { Staged } from "./authoring.ts";
import { refreshCatalog } from "./catalog.ts";
import type { Env } from "./env.ts";
import { isRecord, type PenRecord } from "./pens.ts";
import { publish } from "./publication.ts";
import { READS_PER_DAY, readsName, type Reads } from "./reading.ts";
import { pensBeyondCertificates } from "./registration.ts";
import { blob, listAll, randomId, shuffle, Vault } from "./vault.ts";

/** Rows per statement: two bound values each, under D1's hundred. */
const ROWS = 50;
/** Translations the night makes; the rest wait for the next. */
const NIGHTLY_TRANSLATIONS = 50;
export const READERS = "admin/readers";
export const ALARM = "admin/alarm";

/** What a moderator sees about a pen that read a lot. */
export interface Reader {
  pen: string;
  fullDays: number;
  fast: boolean;
}

/** The night's one pass. Everything that waited for tonight reaches the
 * database together, in random order, and every pen row is written again,
 * changed or not, so that the database's history shows nothing of who did
 * what today. */
export async function night(env: Env): Promise<void> {
  const vault = await Vault.open(env.DATA_KEY);
  const today = day();
  try {
    await refreshCatalog(env);
  } catch {
    // Yesterday's copy still answers; the next night tries again.
  }
  const { statements, done, records } = await reviewsDue(env, vault, today);
  for (let at = 0; at < statements.length; at += ROWS) {
    await env.DB.batch(statements.slice(at, at + ROWS));
  }
  const readers = await rewritePens(env, vault, records);
  await env.BUCKET.put(READERS, await vault.seal("readers", readers));
  await Promise.all(done.map((key) => env.BUCKET.delete(key)));
  for (const { key } of await listAll(env.BUCKET, "reads/")) {
    if (key.slice(6, 16) < today) await env.BUCKET.delete(key);
  }
  if (await pensBeyondCertificates(env, vault)) {
    await env.BUCKET.put(ALARM, today);
  }
  await process(env, false, NIGHTLY_TRANSLATIONS);
  await publish(env, vault);
}

/** The writes of what is due tonight, and the staged objects that are then
 * done with. A text still waiting for a person stays staged. */
async function reviewsDue(env: Env, vault: Vault, today: string) {
  const statements: D1PreparedStatement[] = [];
  const done: string[] = [];
  const records = new Map<string, PenRecord>();
  for (const { key } of await listAll(env.BUCKET, "stage/")) {
    const found = await env.BUCKET.get(key);
    if (!found) continue;
    const bytes = new Uint8Array(await found.arrayBuffer());
    if (isRecord(key)) {
      const record = await vault.open<PenRecord>("stage", bytes);
      records.set(record.pen, record);
      done.push(key);
      continue;
    }
    const review = await vault.open<Staged>("stage", bytes);
    const name = await vault.name("review", review.pen, review.subject);
    const penSeal = await vault.seal("pen", review.pen);
    if (review.remove) {
      if (review.remove > today) continue;
      statements.push(
        env.DB.prepare(
          "UPDATE review SET state = 'deleted', tags = '[]', ai_tags = NULL, ai_dropped = '[]', year = NULL, teachers = NULL, lang = NULL, body = NULL, body_tr = NULL, score = NULL WHERE key = ?1",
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
          `INSERT INTO review (key, id, subject, state, month, tags, ai_dropped, year, teachers, score, pen_enc)
           VALUES (?1, ?2, ?3, 'public', ?4, ?5, ?6, ?7, ?8, ?9, ?10)
           ON CONFLICT (key) DO UPDATE SET tags = excluded.tags, ai_dropped = excluded.ai_dropped,
             year = excluded.year, teachers = excluded.teachers, score = excluded.score,
             state = CASE review.state WHEN 'deleted' THEN 'public' ELSE review.state END,
             body = CASE WHEN ?11 THEN NULL ELSE review.body END,
             lang = CASE WHEN ?11 THEN NULL ELSE review.lang END,
             body_tr = CASE WHEN ?11 THEN NULL ELSE review.body_tr END,
             ai_tags = CASE WHEN ?11 THEN NULL ELSE review.ai_tags END`,
        ).bind(
          name,
          randomId(),
          review.subject,
          today.slice(0, 7),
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
          `INSERT INTO review (key, id, subject, state, month, tags, ai_dropped, lang, body, pen_enc)
           VALUES (?1, ?2, ?3, 'public', ?4, '[]', '[]', ?5, ?6, ?7)
           ON CONFLICT (key) DO UPDATE SET state = 'public', lang = excluded.lang, body = excluded.body,
             body_tr = NULL, ai_tags = NULL`,
        ).bind(name, randomId(), review.subject, today.slice(0, 7), text.lang, text.body, penSeal),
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
      await env.BUCKET.put(key, await vault.seal("stage", rest, true));
    }
  }
  shuffle(statements);
  return { statements, done, records };
}

/** Writes every pen row again, with what was staged today, yesterday's
 * reading folded in. Answers the pens a moderator should look at. */
async function rewritePens(
  env: Env,
  vault: Vault,
  staged: Map<string, PenRecord>,
): Promise<Reader[]> {
  const yesterday = day(-1);
  const readers: Reader[] = [];
  const pending = new Map(staged);
  const write = async (records: PenRecord[]) => {
    const rows = [];
    for (const record of records) {
      const reads = await env.BUCKET.get(
        `reads/${yesterday}/${await readsName(vault, yesterday, record.pen)}`,
      );
      const used: Reads | undefined = reads ? await reads.json<Reads>() : undefined;
      const limit = record.reading?.limit ?? READS_PER_DAY;
      record.fullDays = used && used.count >= limit ? record.fullDays + 1 : 0;
      if (record.fullDays >= 3 || used?.fast) {
        readers.push({ pen: record.pen, fullDays: record.fullDays, fast: used?.fast ?? false });
      }
      if (record.closed) {
        delete record.reading;
        record.fullDays = 0;
      }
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
  return readers;
}
