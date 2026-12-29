import { Refusal, type Bytes } from "../../shared/bytes.ts";
import type { Env } from "./env.ts";
import { Vault } from "./vault.ts";

/** Held while the night moves what waits into the database. It expires, so a
 * night that broke off does not keep authors out. */
const LOCK = "admin/night";
/** Longer than a scheduled run may last. */
const LOCK_MS = 16 * 60_000;
/** A request writes within this long or not at all, so the night knows when
 * the last one that started before it has ended. */
const WRITE_MS = 20_000;
const SETTLED_MS = 30_000;

const unavailable = () => new Refusal(503, "unavailable");

/** One request's hold on the service: what waits in the bucket for its night
 * is read and written through it, sealed and never over someone else's
 * change. */
export class Service {
  private writesUntil = 0;

  private constructor(
    readonly env: Env,
    readonly vault: Vault,
  ) {}

  static async open(env: Env): Promise<Service> {
    return new Service(env, await Vault.open(env.DATA_KEY));
  }

  /** Every request that writes asks this first. */
  async writes(): Promise<void> {
    const until = Date.now() + WRITE_MS;
    const lock = await this.env.BUCKET.get(LOCK);
    if (lock && Date.now() < Number(await lock.text())) throw unavailable();
    this.writesUntil = until;
  }

  /** Refuses a write that the night no longer waits for. */
  inTime(): void {
    if (Date.now() > this.writesUntil) throw unavailable();
  }

  async staged<T>(key: string): Promise<{ value: T; etag: string } | undefined> {
    const found = await this.env.BUCKET.get(key);
    if (!found) return undefined;
    const sealed: Bytes = new Uint8Array(await found.arrayBuffer());
    return { value: await this.vault.open<T>("stage", sealed), etag: found.etag };
  }

  /** Writes what `change` makes of the object, again if someone else wrote it
   * meanwhile. `change` may refuse. */
  async change<T>(
    key: string,
    change: (before: T | undefined) => T | Promise<T>,
  ): Promise<T> {
    for (let attempt = 0; attempt < 5; attempt += 1) {
      const before = await this.staged<T>(key);
      const value = await change(before?.value);
      const sealed = await this.vault.seal("stage", value, true);
      this.inTime();
      const saved = await this.env.BUCKET.put(key, sealed, {
        onlyIf: before ? { etagMatches: before.etag } : absent(),
      });
      if (saved) return value;
    }
    throw unavailable();
  }

  /** Runs `work` while no request writes. */
  async alone(work: () => Promise<void>): Promise<void> {
    await this.env.BUCKET.put(LOCK, String(Date.now() + LOCK_MS));
    try {
      await scheduler.wait(SETTLED_MS);
      await work();
    } finally {
      await this.env.BUCKET.delete(LOCK);
    }
  }
}

/** Only where no object is yet. */
export const absent = (): Headers => new Headers({ "if-none-match": "*" });
