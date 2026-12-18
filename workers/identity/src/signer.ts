import { RSABSSA } from "@cloudflare/blindrsa-ts";
import { decode, Refusal, type Bytes } from "../../shared/bytes.ts";
import { SIGNATURE_BYTES } from "../../shared/certificate.ts";

interface Settings {
  SIGNING_KEY: string;
  SIGNING_KEY_ID: number;
}

const integer = (bytes: Uint8Array): bigint =>
  bytes.reduce((value, byte) => (value << 8n) | BigInt(byte), 0n);

/** Signs blinded pens with the runtime's raw RSA operation, which takes the
 * same time for every key and input. The option that selects it is spelt
 * `supportsRSARAW`; without it the library signs with a slow, variable-time
 * implementation. */
export class Signer {
  readonly current: number;
  private readonly secret: Bytes;

  constructor(settings: Settings) {
    this.current = settings.SIGNING_KEY_ID;
    this.secret = decode(settings.SIGNING_KEY);
  }

  async sign(keyId: number, blinded: Bytes): Promise<Bytes> {
    // A pen first signed by a retired key cannot have its lost answer again.
    if (keyId !== this.current) throw new Refusal(409, "enrolled");
    const key = await crypto.subtle.importKey(
      "pkcs8",
      this.secret,
      { name: "RSA-RAW", hash: "SHA-384" },
      false,
      ["sign"],
    );
    const { n, e } = await this.publicKey();
    const message = integer(blinded);
    if (blinded.length !== SIGNATURE_BYTES || message >= n) {
      throw new Refusal(400, "invalid-request");
    }
    const signature = (await RSABSSA.SHA384.PSS.Randomized({
      supportsRSARAW: true,
    }).blindSign(key, blinded)) as Bytes;
    // RFC 9474 section 4.3 has the signer check its result, which the library
    // leaves out on this path: a faulty one could reveal the key.
    if (power(integer(signature), e, n) !== message) {
      throw new Refusal(500, "unavailable");
    }
    return signature;
  }

  private async publicKey(): Promise<{ n: bigint; e: bigint }> {
    const key = await crypto.subtle.importKey(
      "pkcs8",
      this.secret,
      { name: "RSA-PSS", hash: "SHA-384" },
      true,
      ["sign"],
    );
    const jwk = (await crypto.subtle.exportKey("jwk", key)) as JsonWebKey;
    return {
      n: integer(decode(jwk.n!)),
      e: integer(decode(jwk.e!)),
    };
  }
}

function power(base: bigint, exponent: bigint, modulus: bigint): bigint {
  let result = 1n;
  for (let bits = exponent, square = base; bits > 0n; bits >>= 1n) {
    if (bits & 1n) result = (result * square) % modulus;
    square = (square * square) % modulus;
  }
  return result;
}
