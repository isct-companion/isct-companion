import { base64url } from "jose";

export type Bytes = Uint8Array<ArrayBuffer>;

const encoder = new TextEncoder();

export const utf8 = (text: string): Bytes => encoder.encode(text) as Bytes;

export const encode = (bytes: Uint8Array): string => base64url.encode(bytes);

export const decode = (text: string): Bytes =>
  base64url.decode(text) as Bytes;

export function concat(...parts: Uint8Array[]): Bytes {
  const all = new Uint8Array(parts.reduce((size, part) => size + part.length, 0));
  let at = 0;
  for (const part of parts) {
    all.set(part, at);
    at += part.length;
  }
  return all;
}

export async function sha256(bytes: Bytes): Promise<Bytes> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}

export async function hmac(key: CryptoKey, message: Bytes): Promise<Bytes> {
  return new Uint8Array(await crypto.subtle.sign("HMAC", key, message));
}

export const hmacKey = (secret: Bytes): Promise<CryptoKey> =>
  crypto.subtle.importKey("raw", secret, { name: "HMAC", hash: "SHA-256" }, false, [
    "sign",
  ]);

export const same = (left: Uint8Array, right: Uint8Array): boolean =>
  left.length === right.length && crypto.subtle.timingSafeEqual(left, right);

/** The bytes of a request field, or a refusal when it is not base64url of
 * exactly `length` bytes. */
export function field(value: unknown, length: number): Bytes {
  if (typeof value !== "string") throw new Refusal(400, "invalid-request");
  let bytes: Bytes;
  try {
    bytes = decode(value);
  } catch {
    throw new Refusal(400, "invalid-request");
  }
  if (bytes.length !== length) throw new Refusal(400, "invalid-request");
  return bytes;
}

/** An answer other than success. `code` is the only thing the app reads. */
export class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    readonly detail: Record<string, unknown> = {},
  ) {
    super(code);
  }

  response(): Response {
    return json({ error: this.code, ...this.detail }, this.status);
  }
}

export const json = (value: unknown, status = 200): Response =>
  Response.json(value, { status, headers: { "cache-control": "no-store" } });

/** The request's JSON object, refused when it is longer than `limit`. */
export function object(bytes: Bytes): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(new TextDecoder().decode(bytes));
    if (value && typeof value === "object" && !Array.isArray(value)) {
      return value as Record<string, unknown>;
    }
  } catch {
    // Refused below with everything else that is no object.
  }
  throw new Refusal(400, "invalid-request");
}

export async function body(request: Request, limit: number): Promise<Bytes> {
  if (Number(request.headers.get("content-length") ?? 0) > limit) {
    throw new Refusal(413, "invalid-request");
  }
  const bytes = new Uint8Array(await request.arrayBuffer());
  if (bytes.length > limit) throw new Refusal(413, "invalid-request");
  return bytes;
}
