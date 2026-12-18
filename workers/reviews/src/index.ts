import { body, encode, json, Refusal } from "../../shared/bytes.ts";
import { signedBy } from "../../shared/signed-request.ts";
import { close, mine, remove, submit } from "./authoring.ts";
import type { Env } from "./env.ts";
import { moderate } from "./moderation.ts";
import { night } from "./nightly.ts";
import { registeredPen } from "./pens.ts";
import { checkPass, file, issuePass, report, texts } from "./reading.ts";
import { register } from "./registration.ts";
import { Vault } from "./vault.ts";

const SERVICE = "isctcomp/reviews/v1";
/** 150 reviews with their longest texts. */
const LIMIT = 512 * 1024;

async function route(request: Request, env: Env): Promise<Response> {
  const vault = await Vault.open(env.DATA_KEY);
  const url = new URL(request.url);
  if (url.hostname === env.MODERATION_HOST) return moderate(request, env, vault);
  const where = `${request.method} ${url.pathname}`;
  if (where === "GET /v1/file") return file(request, env);
  const subject = url.pathname.match(/^\/v1\/texts\/([0-9a-f]{8})$/)?.[1];
  if (request.method === "GET" && subject) {
    return json(await texts(env, await checkPass(request, vault), subject));
  }
  const bytes = await body(request, LIMIT);
  if (where === "POST /v1/reports") {
    await report(env, vault, await checkPass(request, vault), bytes);
    return json({});
  }
  const key = await signedBy(request, SERVICE, bytes);
  const pen = encode(key);
  switch (where) {
    case "POST /v1/pen":
      await register(env, vault, key, bytes);
      return json({});
    case "GET /v1/pen":
      return json({ certificate: (await registeredPen(env, vault, pen)).certificate });
    case "POST /v1/pass":
      return json(await issuePass(env, vault, pen));
    case "GET /v1/mine":
      return json(await mine(env, vault, pen));
    case "POST /v1/reviews":
      await submit(env, vault, pen, bytes);
      return json(await mine(env, vault, pen));
    case "POST /v1/reviews/delete":
      await remove(env, vault, pen, bytes);
      return json(await mine(env, vault, pen));
    case "POST /v1/close":
      await close(env, vault, pen, bytes);
      return json({});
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
      return (error instanceof Refusal ? error : new Refusal(500, "unavailable")).response();
    }
  },
  async scheduled(_event, env) {
    await night(env);
  },
} satisfies ExportedHandler<Env>;
