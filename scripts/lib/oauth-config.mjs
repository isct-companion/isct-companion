// Build-time access to config/oauth-clients.yaml. Client IDs are public and
// fixed at build time, not at runtime.
import { readFileSync } from "node:fs";
import { parse } from "yaml";

const root = new URL("../../", import.meta.url);

export function readOAuthClients() {
  return parse(
    readFileSync(new URL("config/oauth-clients.yaml", root), "utf8"),
  );
}

export function googleDriveClientId(target, clients = readOAuthClients()) {
  return clients["google-drive"]?.[target]?.trim() ?? "";
}

function readIdentityConfig() {
  return parse(
    readFileSync(new URL("config/anonymous-identity.yaml", root), "utf8"),
  );
}

/**
 * Build env the Rust core reads for the anonymous identity: its own Google
 * clients and the public keys certificates are checked against. An
 * already-set environment value wins.
 */
export function identityEnv(identity = readIdentityConfig(), env = process.env) {
  const google = identity.google ?? {};
  const keys = (identity["signing-keys"] ?? [])
    .map(({ id, spki }) => `${id}:${spki.trim()}`)
    .join(",");
  return {
    ISCT_IDENTITY_GOOGLE_DESKTOP_CLIENT_ID:
      env.ISCT_IDENTITY_GOOGLE_DESKTOP_CLIENT_ID ?? google.desktop?.trim() ?? "",
    ISCT_IDENTITY_GOOGLE_DESKTOP_CLIENT_SECRET:
      env.ISCT_IDENTITY_GOOGLE_DESKTOP_CLIENT_SECRET ??
      google["desktop-secret"]?.trim() ??
      "",
    ISCT_IDENTITY_GOOGLE_IOS_CLIENT_ID:
      env.ISCT_IDENTITY_GOOGLE_IOS_CLIENT_ID ?? google.ios?.trim() ?? "",
    ISCT_IDENTITY_SIGNING_KEYS: env.ISCT_IDENTITY_SIGNING_KEYS ?? keys,
  };
}

/**
 * Build env for the native backend: Google's Desktop client needs its
 * secret in token requests. An already-set environment value (CI) wins.
 */
export function nativeOAuthEnv(
  clients = readOAuthClients(),
  env = process.env,
) {
  const google = clients["google-drive"] ?? {};
  return {
    ...identityEnv(undefined, env),
    ISCT_GOOGLE_DESKTOP_CLIENT_ID:
      env.ISCT_GOOGLE_DESKTOP_CLIENT_ID ?? google.desktop?.trim() ?? "",
    ISCT_GOOGLE_DESKTOP_CLIENT_SECRET:
      env.ISCT_GOOGLE_DESKTOP_CLIENT_SECRET ??
      google["desktop-secret"]?.trim() ??
      "",
  };
}
