import { encode, Refusal } from "../../shared/bytes.ts";
import { day } from "../../shared/calendar.ts";
import { blob, type Vault } from "./vault.ts";
import type { Env } from "./env.ts";

/** What the service keeps about one pen. It is written to the bucket at once
 * and reaches the database at night with every other pen. */
export interface PenRecord {
  /** The pen's public key, base64url; also its name everywhere here. */
  pen: string;
  certificate: string;
  /** Subjects it has a review of, public or on its way. */
  subjects: string[];
  /** New reviews by semester. */
  quota: Record<string, number>;
  /** Suspensions for a serious reason so far. */
  strikes: number;
  /** `until` is the first free day; null never ends. */
  ban?: { until: string | null; reason: string };
  /** A warning the app shows once its author opens their reviews. */
  warning?: string;
  reading?: { limit: number };
  /** Days in a row that used up the day's reads. */
  fullDays: number;
  closed?: boolean;
}

export const newRecord = (pen: string, certificate: string): PenRecord => ({
  pen,
  certificate,
  subjects: [],
  quota: {},
  strikes: 0,
  fullDays: 0,
});

/** The folder of everything of one pen that waits for its night. */
export const stageFolder = async (vault: Vault, pen: string): Promise<string> =>
  `stage/${encode(await vault.name("stage", pen))}/`;

const RECORD = "pen";
export const isRecord = (key: string): boolean => key.endsWith(`/${RECORD}`);

export async function loadPen(
  env: Env,
  vault: Vault,
  pen: string,
): Promise<PenRecord | undefined> {
  const staged = await env.BUCKET.get((await stageFolder(vault, pen)) + RECORD);
  if (staged) {
    return vault.open("stage", new Uint8Array(await staged.arrayBuffer()));
  }
  const row = await env.DB.prepare("SELECT data FROM pen WHERE key = ?1")
    .bind(await vault.name("pen", pen))
    .first<{ data: unknown }>();
  return row ? vault.open("record", blob(row.data)) : undefined;
}

export async function savePen(
  env: Env,
  vault: Vault,
  record: PenRecord,
): Promise<void> {
  await env.BUCKET.put(
    (await stageFolder(vault, record.pen)) + RECORD,
    await vault.seal("stage", record, true),
  );
}

export async function registeredPen(
  env: Env,
  vault: Vault,
  pen: string,
): Promise<PenRecord> {
  const record = await loadPen(env, vault, pen);
  if (!record || record.closed) throw new Refusal(403, "not-registered");
  return record;
}

export const banned = (record: PenRecord): boolean =>
  record.ban !== undefined &&
  (record.ban.until === null || day() < record.ban.until);
