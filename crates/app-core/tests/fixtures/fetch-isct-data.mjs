import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, readFile, rename, rm, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const run = promisify(execFile);
const published = "fbc21733caf08841030cb5b724d1a9693fab2240";
// These published guides include the groups and marks exercised by the tests.
const groupedGuides = "7bae277807634cf9eec9554bfad5a44a4a77d3ab";
const publishedCatalog = "3b1d91234f7e86a91675fbc1acaa8b1e378e1842";
const files = [
  [
    "e04cdc140331ad21b9909d0a0d48a573562337f6",
    "courses/2026/undergraduate-3.json",
    "subscriptions/data/2026/before.json",
    "952f34a89ef47159847bda5a65a3b898cc05be54a31d97b46a90afc72c3610ba",
  ],
  [
    "cbe3704bfc6970a883c13bf63c8e7356935f86c4",
    "courses/2026/undergraduate-3.json",
    "subscriptions/data/2026/after.json",
    "0cd8503db84c44c8148e30ca9f098e0c54a7c493e20d554cc6867ddc54fbbd23",
  ],
  [
    "3d3603fa68435a1f8e076a4851d0dada3de03700",
    "exam/undergraduate/2026-3q.json",
    "schedule/earlier-exams.json",
    "d02ebc2e3fa9d8c1e3191b8e7101afccd58927c4902129ed7212bdcad8f4046c",
  ],
  [
    publishedCatalog,
    "departments-v2/2026.json",
    "subscriptions/data/2026/departments-v2.json",
    "43fadbac5df95f871a373d6835391b3fcc779722b92bcdaf7d5f273d9fac3e8f",
  ],
  [
    publishedCatalog,
    "courses/2026/undergraduate-4.json",
    "subscriptions/data/2026/courses.json",
    "98fdee8f24a64be677a87b5bea40c8903fed637a428bfde74c340749b5aa43db",
  ],
  [
    published,
    "exam/undergraduate/2026-3q.json",
    "schedule/published-exams.json",
    "84528c2e8ef2e188a045c33b78e4431ce3b27640b18079ae4affe84db050fd59",
  ],
  [
    published,
    "academic-calendar/2026.json",
    "subscriptions/data/2026/academic-calendar.json",
    "2400e72a9bfe9053060590231364f2d06252a6106a95e8851829abe2e32a24b2",
  ],
  [
    groupedGuides,
    "departments/2025/departments.json",
    "subscriptions/data/2025/departments.json",
    "977f37ddaa36672d3bd5d8247d9072f4c50245667f8944a4cd6e0f03f3a99f94",
  ],
  [
    groupedGuides,
    "departments/2026/departments.json",
    "subscriptions/data/2026/departments.json",
    "9420f349eac6a4ee293183925c24ca1b236e386bb5615b3105f84e89d1198ee9",
  ],
];

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

await Promise.all(
  files.map(async ([revision, source, target, digest]) => {
    const path = fileURLToPath(new URL(target, import.meta.url));
    const cached = await readFile(path).catch((error) => {
      if (error.code !== "ENOENT") throw error;
    });
    if (cached && sha256(cached) === digest) return;

    const url = `https://raw.githubusercontent.com/isct-companion/Isct-Data/${revision}/${source}`;
    const { stdout: bytes } = await run(
      "curl",
      ["-fsSL", "--retry", "3", "--retry-all-errors", url],
      { encoding: "buffer" },
    );
    if (sha256(bytes) !== digest)
      throw new Error(`SHA-256 mismatch for ${url}`);
    await mkdir(dirname(path), { recursive: true });
    const temporary = `${path}.${process.pid}.tmp`;
    try {
      await writeFile(temporary, bytes);
      await rename(temporary, path);
    } finally {
      await rm(temporary, { force: true });
    }
    console.log(`Verified ${target}`);
  }),
);
