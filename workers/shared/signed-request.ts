import { concat, field, Refusal, sha256, utf8, type Bytes } from "./bytes.ts";

/** How far a request's own time may be from the server's. */
const WINDOW_SECONDS = 300;

/** Checks that the holder of the key named in the request signed it, for this
 * service, method, path and body, within the last few minutes. Answers the
 * key. A repeat inside the window does what the first one did. */
export async function signedBy(
  request: Request,
  service: "isctcomp/identity/v1" | "isctcomp/reviews/v1",
  body: Bytes,
): Promise<Bytes> {
  const key = field(request.headers.get("x-key"), 32);
  const signature = field(request.headers.get("x-signature"), 64);
  const at = request.headers.get("x-at") ?? "";
  if (!/^\d{1,12}$/.test(at)) throw new Refusal(400, "invalid-request");
  if (Math.abs(Date.now() / 1000 - Number(at)) > WINDOW_SECONDS) {
    // The app signs again by this time.
    throw new Refusal(401, "clock", { now: Math.floor(Date.now() / 1000) });
  }
  const path = new URL(request.url).pathname;
  const message = concat(
    utf8(`${service}\n${request.method}\n${path}\n${at}\n`),
    await sha256(body),
  );
  let valid = false;
  try {
    const publicKey = await crypto.subtle.importKey("raw", key, "Ed25519", false, [
      "verify",
    ]);
    valid = await crypto.subtle.verify("Ed25519", publicKey, signature, message);
  } catch {
    // Not a point on the curve.
  }
  if (!valid) throw new Refusal(401, "signature");
  return key;
}
