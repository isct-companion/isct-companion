import { RSABSSA } from "@cloudflare/blindrsa-ts";
import { concat, type Bytes } from "./bytes.ts";

/** RFC 9474 RSABSSA-SHA384-PSS-Randomized over a 2048-bit key. The salt is 48
 * bytes and the message carries a 32-byte random prefix. */
export const SIGNATURE_BYTES = 256;
export const PREFIX_BYTES = 32;
export const CERTIFICATE_BYTES = 2 + PREFIX_BYTES + SIGNATURE_BYTES;
export const CERTIFICATE_VERSION = 1;

const ALGORITHM = { name: "RSA-PSS", hash: "SHA-384" } as const;

export const verifyingKey = (spki: Bytes): Promise<CryptoKey> =>
  crypto.subtle.importKey("spki", spki, ALGORITHM, true, ["verify"]);

/** A certificate is version ‖ key id ‖ prefix ‖ signature. Whether one of
 * `keys` made that signature over this pen (its Ed25519 public key). */
export async function certifies(
  certificate: Bytes,
  pen: Bytes,
  keys: Map<number, CryptoKey>,
): Promise<boolean> {
  if (
    certificate.length !== CERTIFICATE_BYTES ||
    certificate[0] !== CERTIFICATE_VERSION
  ) {
    return false;
  }
  const key = keys.get(certificate[1]!);
  if (!key) return false;
  const prefix = certificate.slice(2, 2 + PREFIX_BYTES);
  const signature = certificate.slice(2 + PREFIX_BYTES);
  return RSABSSA.SHA384.PSS.Randomized().verify(
    key,
    signature,
    concat(prefix, pen),
  );
}
