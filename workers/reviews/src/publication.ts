import { day } from "../../shared/calendar.ts";
import { catalog } from "./catalog.ts";
import type { Env } from "./env.ts";
import { FILE } from "./reading.ts";
import { blob, type Vault } from "./vault.ts";

/** The upper ends of the grade bands: 0–59, 60–69, 70–79, 80–84, 85–89,
 * 90–94, 95–100. */
const BANDS = [59, 69, 79, 84, 89, 94, 100];
/** Earlier years' tags, packed by `scripts/pack-past.mjs`. */
const PAST = "past.json";

interface Row {
  id: string;
  subject: string;
  month: string;
  tags: string;
  ai_tags: string | null;
  ai_dropped: string;
  year: number | null;
  teachers: string | null;
  text: number;
  score: unknown;
}

/** The file every member downloads: every tag and grade count, and which
 * reviews have a text, without the texts. No pen and no score of one review
 * is in it. */
export async function publish(env: Env, vault: Vault): Promise<void> {
  const { results } = await env.DB.prepare(
    "SELECT id, subject, month, tags, ai_tags, ai_dropped, year, teachers, (state = 'public' AND body IS NOT NULL) AS text, score FROM review WHERE state != 'deleted' ORDER BY id",
  ).all<Row>();
  const scores: Record<string, number[]> = {};
  const reviews = [];
  for (const row of results) {
    if (row.score !== null) {
      const score = await vault.open<number>("score", blob(row.score));
      const bands = (scores[row.subject] ??= BANDS.map(() => 0));
      bands[BANDS.findIndex((top) => score <= top)]! += 1;
    }
    const tags: string[] = JSON.parse(row.tags);
    const dropped: string[] = JSON.parse(row.ai_dropped);
    const added: string[] = JSON.parse(row.ai_tags ?? "[]");
    if (tags.length === 0 && added.length === 0 && !row.text) continue;
    reviews.push({
      id: row.id,
      subject: row.subject,
      month: row.month,
      tags,
      ai: added.filter((tag) => !dropped.includes(tag) && !tags.includes(tag)),
      year: row.year,
      teachers: row.teachers === null ? null : JSON.parse(row.teachers),
      text: row.text === 1,
    });
  }
  const past = await env.BUCKET.get(PAST);
  const pastRows: { subject: string }[] = past ? await past.json() : [];
  const { subjects } = await catalog(env);
  const names = Object.fromEntries(
    [...new Set([...reviews, ...pastRows].map((row) => row.subject).concat(Object.keys(scores)))]
      .filter((id) => subjects[id])
      .map((id) => [id, { ja: subjects[id]!.ja, en: subjects[id]!.en ?? null }]),
  );
  await env.BUCKET.put(
    FILE,
    JSON.stringify({ format: 1, day: day(), past: pastRows, reviews, scores, names }),
    { httpMetadata: { contentType: "application/json" } },
  );
}
