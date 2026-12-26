import { day } from "../../shared/calendar.ts";
import { catalog } from "./catalog.ts";
import { FILE } from "./reading.ts";
import type { Service } from "./service.ts";
import { blob } from "./vault.ts";

/** The upper ends of the grade bands: 0–59, 60–69, 70–79, 80–89, 90–100. */
const BANDS = [59, 69, 79, 89, 100];
/** Earlier years' counts, uploaded once (workers/README.md). */
const PAST = "past.json";

/** Everything said of one year's classes with the same teachers. */
interface PastClass {
  subject: string;
  year: number;
  teachers: string[];
  /** How many answered; null where only one of several teachers is meant. */
  people: number | null;
  tags: Record<string, number>;
  /** People in each band, and how many took it as pass or fail and passed. */
  grades: number[] | null;
  passed: number;
  lengths: {
    report: "final" | "midterm" | "everyClass" | "other";
    unit: "characters" | "words" | "pages";
    low: number | null;
    high: number | null;
    count: number;
  }[];
}

interface Row {
  id: string;
  subject: string;
  tags: string;
  ai_tags: string | null;
  ai_dropped: string;
  year: number | null;
  teachers: string | null;
  text: number;
  score: unknown;
}

/** The file every member downloads: every tag, how many marks fall in each
 * band, and which reviews have a text, without the texts. No pen and no mark
 * of one review is in it. */
export async function publish({ env, vault }: Service): Promise<void> {
  const { results } = await env.DB.prepare(
    "SELECT id, subject, tags, ai_tags, ai_dropped, year, teachers, (state = 'public' AND body IS NOT NULL) AS text, score FROM review WHERE state != 'deleted' ORDER BY id",
  ).all<Row>();
  const grades = new Map<
    string,
    { subject: string; teachers: string[] | null; counts: number[] }
  >();
  const reviews = [];
  for (const row of results) {
    const teachers: string[] | null = row.teachers === null ? null : JSON.parse(row.teachers);
    if (row.score !== null) {
      const score = await vault.open<number>("score", blob(row.score));
      const group = { subject: row.subject, teachers: teachers && [...teachers].sort() };
      const key = JSON.stringify(group);
      const counts = grades.get(key)?.counts ?? BANDS.map(() => 0);
      counts[BANDS.findIndex((top) => score <= top)]! += 1;
      grades.set(key, { ...group, counts });
    }
    const tags: string[] = JSON.parse(row.tags);
    const dropped: string[] = JSON.parse(row.ai_dropped);
    const ai = (JSON.parse(row.ai_tags ?? "[]") as string[]).filter(
      (tag) => !dropped.includes(tag) && !tags.includes(tag),
    );
    if (tags.length === 0 && ai.length === 0 && !row.text) continue;
    reviews.push({
      id: row.id,
      subject: row.subject,
      tags,
      ai,
      year: row.year,
      teachers,
      text: row.text === 1,
    });
  }
  const packed = await env.BUCKET.get(PAST);
  const past: PastClass[] = packed ? await packed.json() : [];
  const marks = [...grades.values()].sort((left, right) =>
    left.subject.localeCompare(right.subject),
  );
  const { subjects } = await catalog(env);
  const named = new Set([...past, ...reviews, ...marks].map((row) => row.subject));
  const names = Object.fromEntries(
    [...named]
      .filter((id) => subjects[id])
      .map((id) => [id, { ja: subjects[id]!.ja, en: subjects[id]!.en ?? null }]),
  );
  await env.BUCKET.put(
    FILE,
    JSON.stringify({ format: 2, day: day(), past, reviews, grades: marks, names }),
    { httpMetadata: { contentType: "application/json" } },
  );
}
