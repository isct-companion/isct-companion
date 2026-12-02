import { readFileSync } from "node:fs";
import { ecosystems } from "./dependency-report.config.mjs";

const report = JSON.parse(readFileSync(process.argv[2], "utf8"));
const repository = report.repositories.local;
const scanned = new Set();
const updates = new Set();
const failures = new Set();
let fileCount = 0;

function code(value) {
  return "`" + value.replaceAll("|", "\\|") + "`";
}

for (const problem of [...report.problems, ...repository.problems]) {
  if (problem.errors?.length || problem.level >= 50) failures.add(problem.msg);
}

for (const [manager, ecosystem] of Object.entries(ecosystems)) {
  const files = repository.packageFiles[manager];
  if (!files?.length) {
    failures.add(`No package files found for ${manager}.`);
    continue;
  }
  scanned.add(ecosystem);
  fileCount += files.length;
  for (const { deps, packageFile } of files) {
    for (const dep of deps) {
      if (dep.lookupFailed || dep.warnings?.length) {
        failures.add(`${code(dep.depName)} in ${code(packageFile)}`);
      }
      for (const update of dep.updates ?? []) {
        const current = dep.lockedVersion ?? dep.currentVersion ?? dep.currentValue;
        const available = update.newVersion ?? update.newValue;
        updates.add(`| ${ecosystem} | ${code(dep.depName)} | ${code(current)} | ${code(available)} |`);
      }
    }
  }
}

console.log("## Dependency updates\n");
if (scanned.size) {
  const unit = fileCount === 1 ? "file" : "files";
  console.log(`Scanned ${fileCount} dependency ${unit} (${[...scanned].join(", ")}).\n`);
}
if (updates.size) {
  console.log("| Ecosystem | Dependency | Current | Available |");
  console.log("| --- | --- | --- | --- |");
  console.log([...updates].sort().join("\n"));
} else if (!failures.size) {
  console.log("All checked dependencies are up to date.");
}
if (failures.size) {
  console.log("\n### Incomplete checks\n");
  for (const failure of [...failures].sort()) console.log(`- ${failure}`);
  process.exitCode = 1;
}
