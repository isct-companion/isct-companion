// Packs earlier years' tag counts into the `past.json` the review service
// publishes with its file. Input: a `tags.jsonl` with one line per class,
// tag and named teacher ({subject, offering, year, teachers, teacher, tag,
// kind, count}). The offering is dropped, as for the app's own reviews,
// which keep only the year; classes of one year with the same teachers and
// tag are added together.
//
//   node workers/reviews/scripts/pack-past.mjs tags.jsonl > past.json
//   npx wrangler r2 object put isct-companion-reviews/past.json --file past.json --remote
import { readFileSync } from "node:fs";

const [input] = process.argv.slice(2);
if (!input) {
  console.error("usage: pack-past.mjs <tags.jsonl>");
  process.exit(2);
}
const tags = new Set(
  JSON.parse(readFileSync(new URL("../../../config/review-tags.json", import.meta.url), "utf8"))
    .tags.map((tag) => tag.id),
);
const rows = new Map();
for (const [index, line] of readFileSync(input, "utf8").split("\n").entries()) {
  if (!line.trim()) continue;
  const { subject, year, teachers, teacher, count, ...rest } = JSON.parse(line);
  // That format spells a tag id with "_" where the tag table has "-".
  const tag = rest.tag.replaceAll("_", "-");
  if (!/^[0-9a-f]{8}$/.test(subject) || !Number.isInteger(year) || !tags.has(tag)
    || !Array.isArray(teachers) || !Number.isInteger(count) || count < 1) {
    throw new Error(`line ${index + 1} is not a tag count`);
  }
  // The catalog's placeholder for "each teacher" names no one.
  const named = teachers.filter((name) => name !== "各教員").sort();
  const row = { subject, year, teachers: named, teacher: teacher ?? null, tag };
  const key = JSON.stringify(row);
  rows.set(key, { ...row, count: (rows.get(key)?.count ?? 0) + count });
}
process.stdout.write(JSON.stringify([...rows.values()]));
