#!/usr/bin/env node
// Maintains an auto-updated CI scope & platform verification board at the top
// of a same-repository pull request body between HTML comment markers.

const START_MARKER = "<!-- pr-check-board:start -->";
const END_MARKER = "<!-- pr-check-board:end -->";

const {
  GH_TOKEN,
  GH_REPO,
  PR_NUMBER,
  GITHUB_SERVER_URL = "https://github.com",
  GITHUB_RUN_ID = "",
  PHASE = "final", // "running" | "final"
  ROUTE_JSON = "{}",
  NEEDS_JSON = "{}",
} = process.env;

if (!GH_TOKEN || !GH_REPO || !PR_NUMBER) {
  console.log("Skipping PR check board: missing GH_TOKEN, GH_REPO, or PR_NUMBER.");
  process.exit(0);
}

const route = JSON.parse(ROUTE_JSON);
const needs = JSON.parse(NEEDS_JSON);
const deferred = new Set(
  String(route.deferred ?? "")
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean),
);

const ROWS = [
  {
    key: "rust",
    label: "Core & FFI (Rust)",
    detail: () =>
      route["core-contracts"] === "true"
        ? "Crate layers + Core & FFI unit contracts"
        : "Crate layers + portable FFI check",
  },
  {
    key: "frontend",
    label: "Desktop Frontend",
    detail: () => "Build + Vitest + typecheck",
  },
  {
    key: "apple",
    label: "macOS (Desktop Rust)",
    detail: () => "Desktop check + Core CLI contracts",
  },
  {
    key: "windows",
    label: "Windows (Desktop Rust)",
    detail: () => "isct-companion + tool-vpn-helper check",
  },
  {
    key: "ios-types",
    label: "iOS (Swift vs Core)",
    detail: () => "Swift bindings & app type-check",
  },
  {
    key: "native-sdk",
    deferredKeys: ["native-android", "native-ios"],
    label: "Mobile SDK (Android / iOS)",
    detail: () => {
      const parts = [];
      if (route["native-android"] === "true" || deferred.has("native-android")) {
        parts.push("Android AAR + Kotlin compile");
      }
      if (route["native-ios"] === "true" || deferred.has("native-ios")) {
        parts.push("iOS Simulator smoke");
      }
      return parts.length > 0 ? parts.join(" + ") : "Native SDK checks";
    },
  },
  {
    key: "android-config",
    label: "Android Gradle Config",
    detail: () => "Gradle configuration check",
  },
  {
    key: "isct-data",
    label: "Isct-Data Contracts",
    detail: () => "Pinned data contract tests",
  },
  {
    key: "campus-map",
    label: "Campus Map Rules",
    detail: () => "Campus map rule suite",
  },
  {
    key: "app-store-tools",
    label: "App Store Tooling",
    detail: () => "Fastlane lane check",
  },
];

function rowState(row) {
  const selected = route[row.key] === "true";
  const isDeferred =
    deferred.has(row.key) ||
    (row.deferredKeys?.some((k) => deferred.has(k)) ?? false);

  if (!selected) {
    if (isDeferred) {
      return {
        kind: "deferred",
        badge: "⏸️ Deferred (Draft)",
        note: "Runs when marked Ready for review",
      };
    }
    return {
      kind: "not-affected",
      badge: "⏭️ Not affected",
      note: "No matching paths changed",
    };
  }

  if (PHASE === "running") {
    return {
      kind: "running",
      badge: "⏳ Running",
      note: row.detail(),
    };
  }

  const result = needs[row.key]?.result ?? "skipped";
  switch (result) {
    case "success":
      return { kind: "passed", badge: "✅ Passed", note: row.detail() };
    case "failure":
      return { kind: "failed", badge: "❌ Failed", note: row.detail() };
    case "cancelled":
      return { kind: "cancelled", badge: "🚫 Cancelled", note: row.detail() };
    default:
      return { kind: "other", badge: `⚠️ ${result}`, note: row.detail() };
  }
}

function progressBar(done, total, width = 10) {
  if (total === 0) return `[${"█".repeat(width)}] 0 / 0 (docs/meta only)`;
  const filled = Math.round((done / total) * width);
  return `\`[${"█".repeat(filled)}${"░".repeat(width - filled)}]\` **${done} / ${total}**`;
}

const evaluated = ROWS.map((row) => ({ row, state: rowState(row) }));
const active = evaluated.filter(
  ({ state }) => state.kind !== "not-affected" && state.kind !== "deferred",
);
const deferredRows = evaluated.filter(({ state }) => state.kind === "deferred");
const passedCount = active.filter(({ state }) => state.kind === "passed").length;
const failedCount = active.filter(({ state }) => state.kind === "failed").length;

const modeLabel =
  route.mode === "draft"
    ? "Draft (fast Linux checks)"
    : route.mode === "full"
      ? "Full release suite"
      : "Ready (full platform gate)";

const runUrl = GITHUB_RUN_ID
  ? `${GITHUB_SERVER_URL}/${GH_REPO}/actions/runs/${GITHUB_RUN_ID}`
  : "";

let headline = "";
if (PHASE === "running") {
  headline =
    active.length === 0
      ? "⚡ Fast-path check running (no build targets affected)"
      : `⏳ Running ${active.length} check(s)`;
} else if (failedCount > 0) {
  headline = `❌ ${failedCount} check(s) failed · ${progressBar(passedCount, active.length)}`;
} else if (route.mode === "draft" && deferredRows.length > 0) {
  headline = `✅ Fast checks passed · ${progressBar(passedCount, active.length)} · ⏸️ ${deferredRows.length} platform check(s) deferred until Ready`;
} else {
  headline = `✅ All required checks passed · ${progressBar(passedCount, active.length)}`;
}

// Show all affected + deferred rows; collapse unaffected rows into one summary line
// so the top of the PR stays compact and easy to scan.
const visibleRows = evaluated.filter(
  ({ state }) => state.kind !== "not-affected",
);
const unaffectedLabels = evaluated
  .filter(({ state }) => state.kind === "not-affected")
  .map(({ row }) => row.label);

const tableRows =
  visibleRows.length > 0
    ? visibleRows
        .map(
          ({ row, state }) =>
            `<tr><td><strong>${row.label}</strong></td><td>${state.badge}</td><td>${state.note}</td></tr>`,
        )
        .join("\n")
    : `<tr><td colspan="3"><em>No build or test targets affected (docs / metadata only).</em></td></tr>`;

const unaffectedNote =
  unaffectedLabels.length > 0
    ? `<p><sub>⏭️ Not affected: ${unaffectedLabels.join(" · ")}</sub></p>`
    : "";

const runLink = runUrl ? ` · <a href="${runUrl}">View CI run</a>` : "";

const board = [
  START_MARKER,
  `<details open>`,
  `<summary><strong>🧭 CI Scope &amp; Platform Checks</strong> · <code>${modeLabel}</code>${runLink}</summary>`,
  ``,
  `<p>${headline}</p>`,
  `<table>`,
  `<thead><tr><th>Scope / Platform</th><th>Status</th><th>Checks</th></tr></thead>`,
  `<tbody>`,
  tableRows,
  `</tbody>`,
  `</table>`,
  unaffectedNote,
  `</details>`,
  END_MARKER,
]
  .filter(Boolean)
  .join("\n");

const apiUrl = `https://api.github.com/repos/${GH_REPO}/pulls/${PR_NUMBER}`;
const headers = {
  Authorization: `Bearer ${GH_TOKEN}`,
  Accept: "application/vnd.github+json",
  "X-GitHub-Api-Version": "2022-11-28",
  "User-Agent": "isct-companion-ci",
};

const getRes = await fetch(apiUrl, { headers });
if (!getRes.ok) {
  console.error(`Failed to read PR #${PR_NUMBER}: ${getRes.status} ${await getRes.text()}`);
  process.exit(1);
}
const pr = await getRes.json();
const currentBody = pr.body ?? "";

let nextBody;
const startIdx = currentBody.indexOf(START_MARKER);
const endIdx = currentBody.indexOf(END_MARKER);
if (startIdx !== -1 && endIdx !== -1 && endIdx > startIdx) {
  nextBody =
    currentBody.slice(0, startIdx) +
    board +
    currentBody.slice(endIdx + END_MARKER.length);
} else if (currentBody.trim().length === 0) {
  nextBody = board;
} else {
  nextBody = `${board}\n\n${currentBody}`;
}

if (nextBody === currentBody) {
  console.log("PR check board already up to date.");
  process.exit(0);
}

const patchRes = await fetch(apiUrl, {
  method: "PATCH",
  headers: { ...headers, "Content-Type": "application/json" },
  body: JSON.stringify({ body: nextBody }),
});
if (!patchRes.ok) {
  console.error(`Failed to update PR #${PR_NUMBER}: ${patchRes.status} ${await patchRes.text()}`);
  process.exit(1);
}
console.log(`Updated PR #${PR_NUMBER} check board (${PHASE}).`);
