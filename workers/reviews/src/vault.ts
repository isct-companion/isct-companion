import {
  concat,
  decode,
  encode,
  hmac,
  utf8,
  type Bytes,
} from "../../shared/bytes.ts";

/** What a keyed name or a ciphertext is for. Each purpose has names of its
 * own, so a name in the bucket never equals one in the database. */
type NamePurpose = "review" | "pen" | "stage" | "fresh" | "reads" | "pass";
type SealPurpose = "pen" | "record" | "score" | "stage" | "key" | "suspension";

/** Padded texts come in steps of this size, so a length says little. */
const PAD = 4096;

/** Keyed names and authenticated encryption under the one data key. */
export class Vault {
  private constructor(
    private readonly names: CryptoKey,
    private readonly seals: CryptoKey,
  ) {}

  static async open(secret: string): Promise<Vault> {
    const root = await crypto.subtle.importKey("raw", decode(secret), "HKDF", false, [
      "deriveKey",
    ]);
    const from = (info: string) => ({
      name: "HKDF",
      hash: "SHA-256",
      salt: new Uint8Array(),
      info: utf8(info),
    });
    return new Vault(
      await crypto.subtle.deriveKey(
        from("isctcomp/reviews/names/v1"),
        root,
        { name: "HMAC", hash: "SHA-256", length: 256 },
        false,
        ["sign"],
      ),
      await crypto.subtle.deriveKey(
        from("isctcomp/reviews/seals/v1"),
        root,
        { name: "AES-GCM", length: 256 },
        false,
        ["encrypt", "decrypt"],
      ),
    );
  }

  name(purpose: NamePurpose, ...parts: string[]): Promise<Bytes> {
    return hmac(this.names, utf8(JSON.stringify([purpose, ...parts])));
  }

  async seal(purpose: SealPurpose, value: unknown, pad = false): Promise<Bytes> {
    let text = JSON.stringify(value);
    if (pad) {
      const size = utf8(text).length;
      text += " ".repeat(Math.ceil((size + 1) / PAD) * PAD - size);
    }
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const sealed = await crypto.subtle.encrypt(
      { name: "AES-GCM", iv, additionalData: utf8(purpose) },
      this.seals,
      utf8(text),
    );
    return concat(iv, new Uint8Array(sealed));
  }

  async open<T>(purpose: SealPurpose, sealed: Uint8Array): Promise<T> {
    const bytes = new Uint8Array(sealed);
    const text = await crypto.subtle.decrypt(
      {
        name: "AES-GCM",
        iv: bytes.slice(0, 12),
        additionalData: utf8(purpose),
      },
      this.seals,
      bytes.slice(12),
    );
    return JSON.parse(new TextDecoder().decode(text)) as T;
  }
}

/** D1 answers a BLOB column as an array of numbers. */
export const blob = (value: unknown): Bytes =>
  new Uint8Array(value as ArrayBuffer) as Bytes;

export const randomId = (): string =>
  encode(crypto.getRandomValues(new Uint8Array(16)));

export function shuffle<T>(items: T[]): T[] {
  for (let last = items.length - 1; last > 0; last -= 1) {
    const other = randomBelow(last + 1);
    [items[last], items[other]] = [items[other]!, items[last]!];
  }
  return items;
}

/** Uniform below `limit`, which is far under 2^32. */
export function randomBelow(limit: number): number {
  const bound = Math.floor(2 ** 32 / limit) * limit;
  for (;;) {
    const [value] = crypto.getRandomValues(new Uint32Array(1));
    if (value! < bound) return value! % limit;
  }
}

export async function listAll(
  bucket: R2Bucket,
  prefix: string,
): Promise<R2Object[]> {
  const found: R2Object[] = [];
  let cursor: string | undefined;
  do {
    const page = await bucket.list({ prefix, cursor });
    found.push(...page.objects);
    cursor = page.truncated ? page.cursor : undefined;
  } while (cursor);
  return found;
}
