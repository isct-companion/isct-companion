export interface Env {
  DB: D1Database;
  /** Private bucket: what waits for its night, read counts, reports and the
   * files the app downloads. */
  BUCKET: R2Bucket;
  AI: Ai;
  IDENTITY: { issued(): Promise<number> };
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
