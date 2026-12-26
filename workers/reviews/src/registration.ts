import { decode, encode, field, object, Refusal, type Bytes } from "../../shared/bytes.ts";
import { certifies, CERTIFICATE_BYTES, verifyingKey } from "../../shared/certificate.ts";
import type { Env } from "./env.ts";
import { changePen, loadPen, newRecord } from "./pens.ts";
import type { Service } from "./service.ts";
import { listAll } from "./vault.ts";

/** One empty object for each pen the database does not have yet, so that
 * counting them reads none. */
export const FRESH = "fresh/";

async function keys(env: Env): Promise<Map<number, CryptoKey>> {
  const found = new Map<number, CryptoKey>();
  for (const [id, spki] of Object.entries(env.CERTIFICATE_KEYS)) {
    found.set(Number(id), await verifyingKey(decode(spki)));
  }
  return found;
}

/** Pens this service knows, against certificates the identity service
 * signed. More pens than certificates means a signing key leaked. */
export async function pensBeyondCertificates(env: Env): Promise<boolean> {
  const row = await env.DB.prepare("SELECT COUNT(*) AS count FROM pen").first<{
    count: number;
  }>();
  const fresh = await listAll(env.BUCKET, FRESH);
  return (row?.count ?? 0) + fresh.length > (await env.IDENTITY.issued());
}

/** A pen's first visit: the certificate shows that some school account
 * enrolled it, and nothing more. A closed pen opens again as it was. */
export async function register(service: Service, key: Bytes, bytes: Bytes): Promise<void> {
  const { env, vault } = service;
  const certificate = field(object(bytes).certificate, CERTIFICATE_BYTES);
  if (!(await certifies(certificate, key, await keys(env)))) {
    throw new Refusal(403, "certificate");
  }
  const pen = encode(key);
  const known = await loadPen(service, pen);
  if (known && !known.closed) return;
  if (!known) {
    // Counted before it is kept: a repeat writes the same object.
    service.inTime();
    await env.BUCKET.put(FRESH + encode(await vault.name("fresh", pen)), "");
    if (await pensBeyondCertificates(env)) {
      throw new Refusal(503, "registration-closed");
    }
  }
  await changePen(service, pen, (record) => ({
    ...(record ?? newRecord(pen, encode(certificate))),
    closed: false,
  }));
}
