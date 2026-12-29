import type { Bytes } from "../../shared/bytes.ts";

export interface Env {
  DB: D1Database;
  /** Private bucket: what waits for its night, read counts, reports and the
   * files the app downloads. */
  BUCKET: R2Bucket;
  AI: Ai;
  /** The identity service's `ForReviews`. */
  IDENTITY: {
    issued(): Promise<number>;
    leave(manageKey: Bytes, signature: Bytes): Promise<void>;
  };
  /** The identity service's public keys by key id, SPKI in base64url. */
  CERTIFICATE_KEYS: Record<string, string>;
  AI_MODEL: string;
  /** The Cloudflare Access application in front of the moderation host. */
  MODERATION_HOST: string;
  ACCESS_ISSUER: string;
  ACCESS_AUDIENCE: string;
  /** 32 random bytes in base64url. Losing it loses every review. */
  DATA_KEY: string;
}
