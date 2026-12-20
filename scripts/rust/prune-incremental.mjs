// Deletes the incremental build output of our crates that no build has used for
// some days: `yarn rust:prune [--days 7] [--dry-run]`.
//
// Repeated builds reuse a crate's folder, but each way of building it (check,
// test, clippy, a feature set, another worktree) makes its own, and nothing
// deletes those. cargo-sweep leaves incremental output alone, so this does it.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";

const { values } = parseArgs({
  options: {
    days: { type: "string", default: "7" },
    "dry-run": { type: "boolean", default: false },
  },
});
const days = Number(values.days);
if (values.days.trim() === "" || !Number.isFinite(days) || days < 0)
  throw new Error("--days takes a number of days");

const metadata = JSON.parse(
  execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  }),
);
const folders = (path) =>
  existsSync(path)
    ? readdirSync(path, { withFileTypes: true })
        .filter((entry) => entry.isDirectory())
        .map((entry) => join(path, entry.name))
    : [];
const size = (path) =>
  readdirSync(path, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .reduce(
      (sum, entry) => sum + statSync(join(entry.parentPath, entry.name)).size,
      0,
    );

// `<build>/<profile>/incremental/<crate>`, or below the target's name.
const build = metadata.build_directory;
const crates = folders(build)
  .flatMap((path) => [path, ...folders(path)])
  .flatMap((path) => folders(join(path, "incremental")));

const oldest = Date.now() - days * 24 * 60 * 60 * 1000;
let freed = 0;
let removed = 0;
for (const path of crates) {
  // Each build of the crate leaves a new session folder in it.
  const used = Math.max(
    ...[path, ...folders(path)].map((at) => statSync(at).mtimeMs),
  );
  if (used > oldest) continue;
  freed += size(path);
  removed += 1;
  if (!values["dry-run"]) rmSync(path, { recursive: true });
}
console.log(
  `${values["dry-run"] ? "Would delete" : "Deleted"} ${removed} of ${crates.length} incremental folders ` +
    `(${Math.round(freed / 1e6)} MB) unused for ${days} days in ${build}`,
);
