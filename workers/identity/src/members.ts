import { Refusal, same, sha256, utf8, type Bytes } from "../../shared/bytes.ts";
import { checkSignature } from "../../shared/signature.ts";
import type { Signer } from "./signer.ts";

interface Member {
  blinded_hash: ArrayBuffer;
  key_id: number;
  replaced: number;
  closed: number;
}

/** D1 answers a BLOB column as an array of numbers. */
const blob = (value: ArrayBuffer | number[]): Bytes =>
  new Uint8Array(value as ArrayBuffer) as Bytes;

/** Bytes of an account's name that make the code its owner can pass on. */
const CODE_BYTES = 8;
const hex = (bytes: Uint8Array): string =>
  [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");

export interface Claim {
  signature: Bytes;
  keyId: number;
}

/** Certifies the blinded pen of an account. The same one again, after its
 * answer was lost, gets the same signature. Another one is refused, unless
 * the account asks to `replace` its lost pen, which it may once. What is
 * refused for good carries the code by which an operator finds the row. */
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
    .prepare("SELECT blinded_hash, key_id, replaced, closed FROM member WHERE person = ?1")
    .bind(person)
    .first<Member>();
  const code = hex(person.subarray(0, CODE_BYTES));
  if (row?.closed) throw new Refusal(409, "account-closed", { code });
  if (row && same(blob(row.blinded_hash), hash)) {
    return { signature: await signer.sign(row.key_id, blinded), keyId: row.key_id };
  }
  if (row && !replace) throw new Refusal(409, "enrolled");
  if (row?.replaced) throw new Refusal(409, "replaced-before", { code });
  // A signature of any other key would be of no use to the app.
  if (keyId !== signer.current) throw new Refusal(409, "certificate");
  const signature = await signer.sign(keyId, blinded);
  // Only on what was read above, so of two requests at once one counts.
  const change = row
    ? db
        .prepare(
          "UPDATE member SET blinded_hash = ?2, key_id = ?3, manage_key = ?4, replaced = 1 WHERE person = ?1 AND blinded_hash = ?5 AND closed = 0",
        )
        .bind(person, hash, keyId, manageKey, blob(row.blinded_hash))
    : db
        .prepare(
          "INSERT INTO member (person, blinded_hash, key_id, manage_key) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (person) DO NOTHING",
        )
        .bind(person, hash, keyId, manageKey);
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

/** What the holder of a manage key signs to close its account. It names no time:
 * a repeat finds the account closed already. */
const LEAVE = utf8("isctcomp/leave/v1");

/** Closes the account for good. The row stays, so that deleting an identity is
 * no way to a new one. An account that has replaced this pen since keeps its
 * other one. */
export async function leave(db: D1Database, manageKey: Bytes, signature: Bytes): Promise<void> {
  await checkSignature(manageKey, signature, LEAVE);
  await db
    .prepare("UPDATE member SET closed = 1 WHERE manage_key = ?1")
    .bind(manageKey)
    .run();
}

export async function issued(db: D1Database): Promise<number> {
  const row = await db
    .prepare("SELECT COALESCE(SUM(count), 0) AS count FROM issued")
    .first<{ count: number }>();
  return row?.count ?? 0;
}
