import { encode, Refusal } from "../../shared/bytes.ts";
import { day } from "../../shared/calendar.ts";
import type { Service } from "./service.ts";
import { blob, type Vault } from "./vault.ts";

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
  /** `until` is the first free day. */
  ban?: { until: string; reason: string };
  /** A warning the app shows with the author's reviews before this day. */
  warning?: { until: string; reason: string };
  /** Its owner deleted it, for good. */
  closed?: boolean;
  /** Closed with everything it wrote, which goes the next night. */
  erase?: boolean;
}

export const newRecord = (pen: string, certificate: string): PenRecord => ({
  pen,
  certificate,
  subjects: [],
  quota: {},
  strikes: 0,
});

/** The folder of everything of one pen that waits for its night. */
export const stageFolder = async (vault: Vault, pen: string): Promise<string> =>
  `stage/${encode(await vault.name("stage", pen))}/`;

const RECORD = "pen";
export const isRecord = (key: string): boolean => key.endsWith(`/${RECORD}`);

const recordKey = async (vault: Vault, pen: string): Promise<string> =>
  (await stageFolder(vault, pen)) + RECORD;

/** The record as the last night wrote it. */
async function stored({ env, vault }: Service, pen: string): Promise<PenRecord | undefined> {
  const row = await env.DB.prepare("SELECT data FROM pen WHERE key = ?1")
    .bind(await vault.name("pen", pen))
    .first<{ data: unknown }>();
  return row ? vault.open("record", blob(row.data)) : undefined;
}

export async function loadPen(service: Service, pen: string): Promise<PenRecord | undefined> {
  const staged = await service.staged<PenRecord>(await recordKey(service.vault, pen));
  return staged?.value ?? stored(service, pen);
}

/** Changes a pen's record. `change` may run again, on a newer record. */
export async function changePen(
  service: Service,
  pen: string,
  change: (record: PenRecord | undefined) => PenRecord,
): Promise<PenRecord> {
  return service.change<PenRecord>(
    await recordKey(service.vault, pen),
    async (staged) => change(staged ?? (await stored(service, pen))),
  );
}

export function registered(record: PenRecord | undefined): PenRecord {
  if (!record) throw new Refusal(403, "not-registered");
  if (record.closed) throw new Refusal(403, "closed");
  return record;
}

export const registeredPen = async (service: Service, pen: string): Promise<PenRecord> =>
  registered(await loadPen(service, pen));

export const banned = (record: PenRecord): boolean =>
  record.ban !== undefined && day() < record.ban.until;
