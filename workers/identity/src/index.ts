import { WorkerEntrypoint } from "cloudflare:workers";
import {
  body,
  decode,
  encode,
  field,
  hmac,
  hmacKey,
  json,
  object,
  Refusal,
  utf8,
  type Bytes,
} from "../../shared/bytes.ts";
import { SIGNATURE_BYTES } from "../../shared/certificate.ts";
import { signedBy } from "../../shared/signed-request.ts";
import { schoolAccount, type Purpose } from "./google.ts";
import {
  collect,
  enrol,
  issued,
  leave,
  removeLeaving,
  replace,
  type Claim,
} from "./members.ts";
import { Signer } from "./signer.ts";

export interface Env {
  DB: D1Database;
  /** The app's two Google clients in the identity project. */
  GOOGLE_CLIENTS: string[];
  SIGNING_KEY_ID: number;
  /** The signing key, PKCS #8 in base64url. It signs pens and nothing else. */
  SIGNING_KEY: string;
  /** 32 random bytes in base64url. Losing it lets everyone enrol again. */
  PERSON_KEY: string;
}

const SERVICE = "isctcomp/identity/v1";
/** A Google ID token is about 1.2 KB. */
const LIMIT = 8 * 1024;

const answer = (claim: Claim): Response =>
  "signature" in claim
    ? json({ signature: encode(claim.signature), keyId: claim.keyId })
    : json({ availableFrom: claim.availableFrom });

async function claim(
  env: Env,
  purpose: Purpose,
  bytes: Bytes,
): Promise<Response> {
  const request = object(bytes);
  const blinded = field(request.blinded, SIGNATURE_BYTES);
  const manageKey = field(request.manageKey, 32);
  if (typeof request.token !== "string") {
    throw new Refusal(400, "invalid-request");
  }
  const sub = await schoolAccount(
    request.token,
    env.GOOGLE_CLIENTS,
    purpose,
    blinded,
    manageKey,
  );
  const person = await hmac(await hmacKey(decode(env.PERSON_KEY)), utf8(sub));
  return answer(
    purpose === "enrol"
      ? await enrol(env.DB, new Signer(env), person, blinded, manageKey)
      : await replace(env.DB, person, blinded, manageKey),
  );
}

async function route(request: Request, env: Env): Promise<Response> {
  const path = new URL(request.url).pathname;
  if (request.method !== "POST") throw new Refusal(404, "not-found");
  const bytes = await body(request, LIMIT);
  switch (path) {
    case "/v1/enrol":
      return claim(env, "enrol", bytes);
    case "/v1/replace":
      return claim(env, "replace", bytes);
    case "/v1/collect": {
      const manageKey = await signedBy(request, SERVICE, bytes);
      const blinded = field(object(bytes).blinded, SIGNATURE_BYTES);
      return answer(await collect(env.DB, new Signer(env), manageKey, blinded));
    }
    case "/v1/leave":
      return json(await leave(env.DB, await signedBy(request, SERVICE, bytes)));
    default:
      throw new Refusal(404, "not-found");
  }
}

export default {
  async fetch(request, env) {
    try {
      return await route(request, env);
    } catch (error) {
      // Logs stay off, and an unexpected error says nothing about its cause.
      return (
        error instanceof Refusal ? error : new Refusal(500, "unavailable")
      ).response();
    }
  },
  async scheduled(_event, env) {
    await removeLeaving(env.DB);
  },
} satisfies ExportedHandler<Env>;

/** For the reviews service's binding only: it has no public route. */
export class Audit extends WorkerEntrypoint<Env> {
  /** How many pens this service ever certified. */
  issued(): Promise<number> {
    return issued(this.env.DB);
  }
}
