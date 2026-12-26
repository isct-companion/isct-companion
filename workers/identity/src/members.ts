import { day, month, monthsBetween } from "../../shared/calendar.ts";
import { Refusal, same, sha256, type Bytes } from "../../shared/bytes.ts";
import type { Signer } from "./signer.ts";

/** An account replaces a lost pen once in this many months, and is deleted once
 * its last claim is this old. */
const CLAIM_MONTHS = 12;

interface Member {
  blinded_hash: ArrayBuffer;
  key_id: number;
  month: string;
  replaced: number;
}

/** D1 answers a BLOB column as an array of numbers. */
const blob = (value: ArrayBuffer | number[]): Bytes =>
  new Uint8Array(value as ArrayBuffer) as Bytes;

export interface Claim {
  signature: Bytes;
  keyId: number;
}

/** Certifies the blinded pen of an account. The same one again, after its
 * answer was lost, gets the same signature. Another one is refused, unless
 * the account asked to `replace` its lost pen. */
export async function claim(
  db: D1Database,
  signer: Signer,
  person: Bytes,
  { blinded, keyId, manageKey, replace }: {
    blinded: Bytes;
    /** The key the app blinded the pen for. */
    keyId: number;
    manageKey: Bytes;
    replace: boolean;
  },
): Promise<Claim> {
  const hash = await sha256(blinded);
  const row = await db
    .prepare("SELECT blinded_hash, key_id, month, replaced FROM member WHERE person = ?1")
    .bind(person)
    .first<Member>();
  if (row && same(blob(row.blinded_hash), hash)) {
    return { signature: await signer.sign(row.key_id, blinded), keyId: row.key_id };
  }
  if (row && !replace) throw new Refusal(409, "enrolled");
  const now = month();
  if (row?.replaced && monthsBetween(row.month, now) < CLAIM_MONTHS) {
    throw new Refusal(409, "replaced-recently", { month: row.month });
  }
  // A signature of any other key would be of no use to the app.
  if (keyId !== signer.current) throw new Refusal(409, "certificate");
  const signature = await signer.sign(keyId, blinded);
  // Only on what was read above, so of two requests at once one counts.
  const change = row
    ? db
        .prepare(
          "UPDATE member SET blinded_hash = ?2, key_id = ?3, manage_key = ?4, month = ?5, replaced = 1, leaving_from = NULL WHERE person = ?1 AND blinded_hash = ?6",
        )
        .bind(person, hash, keyId, manageKey, now, blob(row.blinded_hash))
    : db
        .prepare(
          "INSERT INTO member (person, blinded_hash, key_id, manage_key, month) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (person) DO NOTHING",
        )
        .bind(person, hash, keyId, manageKey, now);
  const [changed] = await db.batch([
    change,
    db
      .prepare(
        "INSERT INTO issued (key_id, count) SELECT ?1, 1 WHERE changes() > 0 ON CONFLICT (key_id) DO UPDATE SET count = count + 1",
      )
      .bind(keyId),
  ]);
  // The other request decides what this one gets.
  if (!changed?.meta.changes) {
    return claim(db, signer, person, { blinded, keyId, manageKey, replace: false });
  }
  return { signature, keyId };
}

/** Asks for the row to go, and answers the day it does: once its last claim is
 * a year old. Leaving and enrolling again is then no faster way to a new pen. */
export async function leave(db: D1Database, manageKey: Bytes): Promise<{ from: string }> {
  const row = await db
    .prepare("SELECT month, leaving_from FROM member WHERE manage_key = ?1")
    .bind(manageKey)
    .first<{ month: string; leaving_from: string | null }>();
  if (!row) throw new Refusal(404, "not-enrolled");
  if (row.leaving_from) return { from: row.leaving_from };
  const yearOld = `${Number(row.month.slice(0, 4)) + 1}${row.month.slice(4)}-01`;
  const from = day() > yearOld ? day() : yearOld;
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
