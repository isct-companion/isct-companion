import { day, month, monthsBetween } from "../../shared/calendar.ts";
import { Refusal, same, sha256, type Bytes } from "../../shared/bytes.ts";
import type { Signer } from "./signer.ts";

/** A lost pen is replaced this many days after it was asked for, and an
 * account replaces one, or is deleted, once its last claim is this old. */
const WAIT_DAYS = 30;
const CLAIM_MONTHS = 12;

interface Member {
  person: ArrayBuffer;
  blinded_hash: ArrayBuffer;
  key_id: number;
  month: string;
  replaced: number;
  pending: ArrayBuffer | null;
  pending_from: string | null;
}

const COLUMNS =
  "person, blinded_hash, key_id, month, replaced, pending, pending_from";

/** D1 answers a BLOB column as an array of numbers. */
const blob = (value: ArrayBuffer | number[]): Bytes =>
  new Uint8Array(value as ArrayBuffer) as Bytes;

const counted = (db: D1Database, keyId: number): D1PreparedStatement =>
  db
    .prepare(
      "INSERT INTO issued (key_id, count) VALUES (?1, 1) ON CONFLICT (key_id) DO UPDATE SET count = count + 1",
    )
    .bind(keyId);

export type Claim =
  | { signature: Bytes; keyId: number }
  | { availableFrom: string };

/** The first claim of an account, or the same one again after its answer was
 * lost: the same blinded pen always gets the same signature. */
export async function enrol(
  db: D1Database,
  signer: Signer,
  person: Bytes,
  blinded: Bytes,
  manageKey: Bytes,
): Promise<Claim> {
  const hash = await sha256(blinded);
  const row = await find(db, person);
  if (row) {
    if (!same(blob(row.blinded_hash), hash)) throw new Refusal(409, "enrolled");
    return { signature: await signer.sign(row.key_id, blinded), keyId: row.key_id };
  }
  const keyId = signer.current;
  const signature = await signer.sign(keyId, blinded);
  try {
    await db.batch([
      db
        .prepare(
          "INSERT INTO member (person, blinded_hash, key_id, manage_key, month) VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(person, hash, keyId, manageKey, month()),
      counted(db, keyId),
    ]);
  } catch (error) {
    // Two requests of one account at once: answer from the other one's row.
    if (!(await find(db, person))) throw error;
    return enrol(db, signer, person, blinded, manageKey);
  }
  return { signature, keyId };
}

/** Puts a replacement in line. Asking again while one waits replaces the
 * waiting one and starts its days again, so no account gains a pen by it. */
export async function replace(
  db: D1Database,
  person: Bytes,
  blinded: Bytes,
  manageKey: Bytes,
): Promise<Claim> {
  const row = await find(db, person);
  if (!row) throw new Refusal(404, "not-enrolled");
  if (row.pending && row.pending_from && same(blob(row.pending), blinded)) {
    return { availableFrom: row.pending_from };
  }
  const now = month();
  if (
    !row.pending &&
    row.replaced &&
    monthsBetween(row.month, now) < CLAIM_MONTHS
  ) {
    throw new Refusal(409, "replaced-recently", { month: row.month });
  }
  const availableFrom = day(WAIT_DAYS);
  await db
    .prepare(
      "UPDATE member SET pending = ?2, pending_from = ?3, manage_key = ?4, month = ?5, replaced = 1, leaving_from = NULL WHERE person = ?1",
    )
    .bind(person, blinded, availableFrom, manageKey, now)
    .run();
  return { availableFrom };
}

/** Signs a replacement whose days have passed. `manageKey` signed the
 * request, so this needs no Google sign-in. */
export async function collect(
  db: D1Database,
  signer: Signer,
  manageKey: Bytes,
  blinded: Bytes,
): Promise<Claim> {
  const row = await db
    .prepare(`SELECT ${COLUMNS} FROM member WHERE manage_key = ?1`)
    .bind(manageKey)
    .first<Member>();
  if (!row) throw new Refusal(404, "not-enrolled");
  const hash = await sha256(blinded);
  if (!row.pending || !row.pending_from) {
    if (!same(blob(row.blinded_hash), hash)) throw new Refusal(409, "enrolled");
    return { signature: await signer.sign(row.key_id, blinded), keyId: row.key_id };
  }
  if (!same(blob(row.pending), blinded)) throw new Refusal(409, "enrolled");
  if (day() < row.pending_from) return { availableFrom: row.pending_from };
  const keyId = signer.current;
  const signature = await signer.sign(keyId, blinded);
  const person = blob(row.person);
  // Guarded by `pending`, so two requests at once count one certificate.
  const [updated] = await db.batch([
    db
      .prepare(
        "UPDATE member SET blinded_hash = ?2, key_id = ?3, pending = NULL, pending_from = NULL WHERE person = ?1 AND pending = ?4",
      )
      .bind(person, hash, keyId, blinded),
    db
      .prepare(
        "INSERT INTO issued (key_id, count) SELECT ?1, 1 WHERE changes() > 0 ON CONFLICT (key_id) DO UPDATE SET count = count + 1",
      )
      .bind(keyId),
  ]);
  if (!updated?.meta.changes) return collect(db, signer, manageKey, blinded);
  return { signature, keyId };
}

/** Asks for the row to go, and answers the day it does: once its last claim is
 * a year old, and no sooner than a lost pen would be replaced. Leaving and
 * enrolling again is then no faster way to a new pen. */
export async function leave(db: D1Database, manageKey: Bytes): Promise<{ from: string }> {
  const row = await db
    .prepare("SELECT month, leaving_from FROM member WHERE manage_key = ?1")
    .bind(manageKey)
    .first<{ month: string; leaving_from: string | null }>();
  if (!row) throw new Refusal(404, "not-enrolled");
  if (row.leaving_from) return { from: row.leaving_from };
  const yearOld = `${Number(row.month.slice(0, 4)) + 1}${row.month.slice(4)}-01`;
  const waited = day(WAIT_DAYS);
  const from = waited > yearOld ? waited : yearOld;
  await db
    .prepare("UPDATE member SET leaving_from = ?2 WHERE manage_key = ?1")
    .bind(manageKey, from)
    .run();
  return { from };
}

/** The nightly pass: rows whose owners left and whose day has come. */
export async function removeLeaving(db: D1Database): Promise<void> {
  await db.prepare("DELETE FROM member WHERE leaving_from <= ?1").bind(day()).run();
}

export async function issued(db: D1Database): Promise<number> {
  const row = await db
    .prepare("SELECT COALESCE(SUM(count), 0) AS count FROM issued")
    .first<{ count: number }>();
  return row?.count ?? 0;
}

function find(db: D1Database, person: Bytes): Promise<Member | null> {
  return db
    .prepare(`SELECT ${COLUMNS} FROM member WHERE person = ?1`)
    .bind(person)
    .first<Member>();
}
