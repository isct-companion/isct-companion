import { decode, encode, field, object, Refusal, type Bytes } from "../../shared/bytes.ts";
import { certifies, CERTIFICATE_BYTES, verifyingKey } from "../../shared/certificate.ts";
import type { Env } from "./env.ts";
import { isRecord, loadPen, newRecord, savePen } from "./pens.ts";
import { listAll, type Vault } from "./vault.ts";

async function keys(env: Env): Promise<Map<number, CryptoKey>> {
  const found = new Map<number, CryptoKey>();
  for (const [id, spki] of Object.entries(env.CERTIFICATE_KEYS)) {
    found.set(Number(id), await verifyingKey(decode(spki)));
  }
  return found;
}

/** Pens this service knows, against certificates the identity service
 * signed. More pens than certificates means a signing key leaked. */
export async function pensBeyondCertificates(
  env: Env,
  vault: Vault,
): Promise<boolean> {
  const row = await env.DB.prepare("SELECT COUNT(*) AS count FROM pen").first<{
    count: number;
  }>();
  let pens = row?.count ?? 0;
  for (const { key } of await listAll(env.BUCKET, "stage/")) {
    if (!isRecord(key)) continue;
    const staged = await env.BUCKET.get(key);
    if (!staged) continue;
    const { pen } = await vault.open<{ pen: string }>(
      "stage",
      new Uint8Array(await staged.arrayBuffer()),
    );
    const stored = await env.DB.prepare("SELECT 1 FROM pen WHERE key = ?1")
      .bind(await vault.name("pen", pen))
      .first();
    if (!stored) pens += 1;
  }
  return pens > (await env.IDENTITY.issued());
}

/** A pen's first visit: the certificate shows that some school account
 * enrolled it, and nothing more. A closed pen opens again as it was. */
export async function register(
  env: Env,
  vault: Vault,
  key: Bytes,
  bytes: Bytes,
): Promise<void> {
  const certificate = field(object(bytes).certificate, CERTIFICATE_BYTES);
  if (!(await certifies(certificate, key, await keys(env)))) {
    throw new Refusal(403, "certificate");
  }
  const pen = encode(key);
  const record = await loadPen(env, vault, pen);
  if (record) {
    if (record.closed) await savePen(env, vault, { ...record, closed: false });
    return;
  }
  if (await pensBeyondCertificates(env, vault)) {
    throw new Refusal(503, "registration-closed");
  }
  await savePen(env, vault, newRecord(pen, encode(certificate)));
}
