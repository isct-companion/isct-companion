import { createRemoteJWKSet, errors, jwtVerify } from "jose";
import { concat, encode, Refusal, sha256, utf8, type Bytes } from "../../shared/bytes.ts";

const KEYS = createRemoteJWKSet(
  new URL("https://www.googleapis.com/oauth2/v3/certs"),
);
const SCHOOL = "m.isct.ac.jp";

export type Purpose = "enrol" | "replace";

/** The nonce the app puts in its Google sign-in, so that a token signs only
 * the blinded pen it was requested for. */
async function nonce(
  purpose: Purpose,
  blinded: Bytes,
  manageKey: Bytes,
): Promise<string> {
  const label = utf8(`isctcomp/${purpose}/v2`);
  return encode(
    await sha256(concat(label, await sha256(blinded), manageKey)),
  );
}

/** The `sub` of a genuine, fresh school Google account token made for this
 * request. Nothing of the token is kept. */
export async function schoolAccount(
  token: string,
  clients: string[],
  purpose: Purpose,
  blinded: Bytes,
  manageKey: Bytes,
): Promise<string> {
  let claims;
  try {
    claims = (
      await jwtVerify(token, KEYS, {
        algorithms: ["RS256"],
        issuer: ["https://accounts.google.com", "accounts.google.com"],
        audience: clients,
        maxTokenAge: "10m",
        clockTolerance: 5,
        requiredClaims: ["exp", "sub", "nonce"],
      })
    ).payload;
  } catch (error) {
    if (error instanceof errors.JWKSTimeout) {
      throw new Refusal(503, "unavailable");
    }
    throw new Refusal(401, "google");
  }
  if (claims.hd !== SCHOOL || claims.email_verified !== true) {
    throw new Refusal(403, "not-school");
  }
  if (
    !claims.sub ||
    claims.nonce !== (await nonce(purpose, blinded, manageKey))
  ) {
    throw new Refusal(401, "google");
  }
  return claims.sub;
}
