#!/usr/bin/env node
// Keeps one comment on a pull request with the results of its latest Platform
// checks run. Everything shown is read from that run, and the headline is the
// run's own conclusion, so the board cannot disagree with the gate.
// DRY_RUN=1 prints the comment instead of posting it.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const MARKER = "<!-- pr-check-board -->";
const { GH_REPO, RUN_ID, DRY_RUN } = process.env;

const ROUTE_JOB = "Plan / Route checks";
const GATE_JOB = "Platform checks";
/** The job names behind the route script's `deferred=` keys. */
const DEFERRED_JOBS = {
  apple: "Desktop / macOS Rust",
  windows: "Desktop / Windows Rust",
  "ios-types": "iOS / Swift type-check",
  "android-config": "Android / Gradle config",
  // A Draft skips the whole reusable workflow, which GitHub lists as one job.
  "native-android": "Mobile / Native SDK",
  "native-ios": "Mobile / Native SDK",
  "isct-data": "Data / Isct-Data contracts",
  "campus-map": "Data / Campus map rules",
  "app-store-tools": "Release / App Store tooling",
};
const RESULTS = {
  success: "✅ Passed",
  failure: "❌ Failed",
  timed_out: "❌ Timed out",
  cancelled: "🚫 Cancelled",
  skipped: "⏭️ Not affected",
};

const gh = (...args) => execFileSync("gh", args, { encoding: "utf8" });
const api = (path, ...args) =>
  JSON.parse(gh("api", `repos/${GH_REPO}/${path}`, ...args));

// The run name (platform-checks.yml) says which pull request a run is for, since
// one branch can have several. Whatever run this update was started for, it
// shows the pull request's current one, so a late or dropped update is harmless.
const RUN_NAME = /^PR #(\d+) (Draft|Ready) → (\S+) · /;
const describe = (run) => {
  const [, number, mode, base] = RUN_NAME.exec(run.display_title) ?? [];
  return { number: Number(number), mode, base };
};

const started = api(`actions/runs/${RUN_ID}`);
if (!RUN_NAME.test(started.display_title)) {
  console.log(`Run ${RUN_ID} is not named after a pull request.`);
  process.exit(0);
}
const pr = api(`pulls/${describe(started).number}`);
const run = api(
  `actions/workflows/${started.workflow_id}/runs?event=pull_request&head_sha=${pr.head.sha}&per_page=100`,
).workflow_runs.find((candidate) => {
  const { number, base } = describe(candidate);
  return number === pr.number && base === pr.base.ref;
});
if (pr.state !== "open" || !run) {
  console.log(
    `PR #${pr.number} is closed or has no run for its current commit.`,
  );
  process.exit(0);
}

const runLink = `[View CI run](${run.html_url})`;
const draft = describe(run).mode === "Draft";
const suite = draft ? "Draft: fast Linux checks" : "Ready: routed checks";
const board =
  run.status === "completed"
    ? results()
    : [`⏳ **Running** · ${suite} · ${runLink}`];
const body = [MARKER, "### 🧭 Platform checks", "", ...board].join("\n");

if (DRY_RUN) {
  console.log(`PR #${pr.number}\n${body}`);
} else {
  const comment = api(
    `issues/${pr.number}/comments?per_page=100`,
    "--paginate",
  ).find(
    ({ user, body }) =>
      user.login === "github-actions[bot]" && body.startsWith(MARKER),
  );
  api(
    comment ? `issues/comments/${comment.id}` : `issues/${pr.number}/comments`,
    "--method",
    comment ? "PATCH" : "POST",
    "-f",
    `body=${body}`,
  );
  console.log(`Updated the check board on PR #${pr.number}.`);
}

function results() {
  const { jobs } = api(`actions/runs/${run.id}/jobs?per_page=100`);
  const plan = draft ? deferredJobs() : [];
  const waiting = plan ?? [];
  const checks = jobs.filter(
    ({ name, conclusion }) =>
      !name.startsWith(GATE_JOB) &&
      !(name === ROUTE_JOB && conclusion === "success"),
  );
  const ran = checks.filter(({ conclusion }) => conclusion !== "skipped");
  const skipped = checks.filter(({ conclusion }) => conclusion === "skipped");
  const passed = ran.filter(({ conclusion }) => conclusion === "success");

  let headline = `❌ **Checks failed** · ${passed.length} / ${ran.length} passed`;
  if (run.conclusion === "cancelled") headline = "🚫 **Run cancelled**";
  if (run.conclusion === "success") {
    headline =
      ran.length > 0
        ? `✅ **Checks passed** · ${passed.length} / ${ran.length}`
        : "✅ **No check ran**";
  }
  if (waiting.length > 0) {
    headline += ` · ⏸️ ${waiting.length} wait until Ready for review`;
  }

  const row = ({ name, conclusion, html_url: url }) => {
    let result = RESULTS[conclusion] ?? conclusion;
    if (conclusion === "skipped") {
      if (!plan) result = "⏭️ Not affected, or waits until Ready";
      if (waiting.some((job) => name.startsWith(job)))
        result = "⏸️ Waits until Ready";
    }
    // GitHub names a skipped matrix job after the expression.
    const label = name.replace(/ \(.*matrix\..*\)$/, "").replace(/[`|\n]/g, "");
    return `| \`${label}\` | ${conclusion === "skipped" ? result : `[${result}](${url})`} |`;
  };
  return [
    `${headline} · ${suite} · ${runLink}`,
    "",
    "| Check | Result |",
    "| --- | --- |",
    ...[...ran, ...skipped].map(row),
  ];
}

/** Names of the jobs this Draft run left for later, from its newest attempt
 * that routed (a partial re-run does not route again); null when they cannot be
 * read, so the run's own result is still posted. */
function deferredJobs() {
  try {
    const newest = api(`actions/runs/${run.id}/artifacts?per_page=100`)
      .artifacts.map(({ name }) => /^deferred-checks-(\d+)$/.exec(name))
      .filter(Boolean)
      .sort((a, b) => b[1] - a[1])[0]?.[0];
    if (!newest) return null;
    const dir = mkdtempSync(join(tmpdir(), "deferred-checks-"));
    gh(
      "run",
      "download",
      String(run.id),
      "--repo",
      GH_REPO,
      "--name",
      newest,
      "--dir",
      dir,
    );
    const keys = readFileSync(join(dir, readdirSync(dir)[0]), "utf8").trim();
    return [
      ...new Set(keys.split(",").map((key) => DEFERRED_JOBS[key])),
    ].filter(Boolean);
  } catch (error) {
    console.warn(
      `::warning::Could not read the deferred checks: ${error.message}`,
    );
    return null;
  }
}
