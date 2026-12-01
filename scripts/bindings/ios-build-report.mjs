import {
  appendFileSync,
  closeSync,
  mkdtempSync,
  openSync,
  readFileSync,
  rmSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { root, run } from "./common.mjs";

const summary = process.env.GITHUB_STEP_SUMMARY;
if (summary) {
  appendFileSync(
    summary,
    "| iOS SDK phase | Seconds | Third-party artifacts rebuilt | Third-party artifacts reused |\n" +
      "| --- | ---: | ---: | ---: |\n",
  );
}

export function reportStep(phase, build) {
  const start = performance.now();
  const { rebuilt = "—", reused = "—" } = build() ?? {};
  if (summary) {
    const seconds = ((performance.now() - start) / 1000).toFixed(2);
    const row = `| ${phase} | ${seconds} | ${rebuilt} | ${reused} |`;
    console.log(row);
    appendFileSync(summary, row + "\n");
  }
}

export function reportCargo(phase, args, options) {
  if (!summary) return run("cargo", args, options);

  reportStep(phase, () => {
    // Keep Cargo's console diagnostics and read its artifact records separately.
    const directory = mkdtempSync(join(tmpdir(), "isct-ios-cargo-"));
    const events = join(directory, "events.jsonl");
    const output = openSync(events, "w");
    try {
      run("cargo", [...args, "--message-format=json-render-diagnostics"], {
        ...options,
        stdio: ["inherit", output, "inherit"],
      });
      let rebuilt = 0;
      let reused = 0;
      for (const line of readFileSync(events, "utf8").split("\n")) {
        if (!line.startsWith("{")) continue;
        const event = JSON.parse(line);
        if (event.reason !== "compiler-artifact") continue;
        if (event.manifest_path.startsWith(root + "/")) continue;
        if (event.fresh) reused++;
        else rebuilt++;
      }
      return { rebuilt, reused };
    } finally {
      closeSync(output);
      rmSync(directory, { recursive: true, force: true });
    }
  });
}
