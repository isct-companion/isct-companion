import { Refusal, type Bytes } from "./bytes.ts";

/** Refuses unless the holder of the Ed25519 `key` signed `message`. */
export async function checkSignature(key: Bytes, signature: Bytes, message: Bytes): Promise<void> {
  let valid = false;
  try {
    const publicKey = await crypto.subtle.importKey("raw", key, "Ed25519", false, ["verify"]);
    valid = await crypto.subtle.verify("Ed25519", publicKey, signature, message);
  } catch {
    // Not a point on the curve.
  }
  if (!valid) throw new Refusal(401, "signature");
}
