// Build and release tooling: the third-party notices that ship beside the
// binary, the OAuth client configuration the native builds are handed, and the
// generated design tokens. These protect what a release contains, so they drive
// the real generators in `scripts/` and `design/` and read committed files
// through the harness. Plain node: nothing here touches the DOM.
import path from "node:path";
import os from "node:os";
import {
  mkdtempSync,
  writeFileSync,
  readFileSync,
  readdirSync,
  rmSync,
  mkdirSync,
  cpSync,
  existsSync,
} from "node:fs";
import { spawnSync } from "node:child_process";
import { describe, expect, it } from "vitest";

import { readRepoFile, repositoryRoot } from "@tests/harness";

import {
  gap,
  invalidated,
  render,
  runSheet,
  validate,
} from "@repo/scripts/checks/manual-acceptance.mjs";
import { parse as parseYaml } from "yaml";
import { staleOutputs } from "@repo/design/build.mjs";
import {
  buildNotices,
  packageRoot,
  renderNotices,
} from "@repo/scripts/desktop/third-party-notices.mjs";
import {
  googleDriveClientId,
  nativeOAuthEnv,
  readOAuthClients,
} from "@repo/scripts/lib/oauth-config.mjs";
import { readVersions } from "@repo/scripts/release/versions.mjs";
import { tsFunctionRows } from "@repo/scripts/checks/code-quality/functions.mjs";
import { parse as parseTs } from "@babel/parser";

/** A bundled module id, as Vite would report it, for a package in node_modules. */
const bundledModule = (...parts) =>
  path.join(repositoryRoot, "node_modules", ...parts);

/** A repository-relative path, for the harness file readers. */
const rel = (absolute) => path.relative(repositoryRoot, absolute);

/** Copies committed files into `root`, for a script that rewrites or packages
 * them in place. */
function copyFromRepository(root, names) {
  for (const name of names) {
    const dest = path.join(root, name);
    mkdirSync(path.dirname(dest), { recursive: true });
    cpSync(path.join(repositoryRoot, name), dest);
  }
}

/** The files the release script reads to validate a version. */
const VERSIONED_FILES = [
  "package.json",
  "apps/desktop/package.json",
  "apps/desktop/src-tauri/tauri.conf.json",
  "apps/desktop/src-tauri/Cargo.toml",
  "Cargo.lock",
  "LICENSE",
  "docs/legal/NOTICE.md",
  "docs/legal/NOTICE.ja.md",
  "scripts/desktop/desktop-release.mjs",
  "scripts/release/versions.mjs",
];

describe("third-party notices", () => {
  const notices = buildNotices({
    moduleIds: [
      bundledModule("react", "index.js"),
      bundledModule("react-dom", "index.js"),
    ],
  });

  it("maps a bundled module path to the package root that owns it, scoped or not", () => {
    const nm = `${path.sep}app${path.sep}node_modules${path.sep}`;
    expect(packageRoot(`${nm}react${path.sep}index.js`)).toBe(`${nm}react`);
    expect(
      packageRoot(
        `${nm}@radix-ui${path.sep}react-dialog${path.sep}esm${path.sep}x.mjs?v=1`,
      ),
    ).toBe(`${nm}@radix-ui${path.sep}react-dialog`);
    // Vite reports virtual modules with a leading NUL; the real path is inside.
    expect(packageRoot(`\0${nm}react${path.sep}index.js`)).toBe(`${nm}react`);
    // A first-party module ships under the app's own licence, not a package's.
    expect(packageRoot(`${path.sep}app${path.sep}src${path.sep}main.tsx`)).toBe(
      undefined,
    );
  });

  it("lists the bundled npm packages and the OCR runtime in the notices", () => {
    const names = notices.components.map((item) => item.name);
    expect(names).toEqual(
      expect.arrayContaining(["react", "react-dom", "LiteRT"]),
    );
    // Every component must carry a licence text, or the release ships none.
    for (const item of notices.components) {
      expect(item.texts.length).toBeGreaterThan(0);
      for (const index of item.texts)
        expect(notices.texts[index]).toEqual(expect.any(String));
    }
  });

  it("stores each licence text once", () => {
    expect(new Set(notices.texts).size).toBe(notices.texts.length);
  });

  it("renders each packaged name with the licence text it references", () => {
    const text = renderNotices(notices);
    expect(text).toContain("react-dom");
    expect(text).toContain("Copyright (c) Meta Platforms");
  });
});

describe("OAuth client configuration", () => {
  it("resolves the desktop client id from the committed OAuth config", () => {
    const committed = readRepoFile("config/oauth-clients.yaml");
    const desktop = googleDriveClientId("desktop");
    expect(desktop).toMatch(/^\d+-[a-z0-9]+\.apps\.googleusercontent\.com$/);
    expect(committed).toContain(desktop);
  });

  it("gives the iOS app its own client id and no other platform's", () => {
    const project = readRepoFile("apps/ios/project.yml");
    expect(project).toContain(
      `ISCT_GOOGLE_IOS_CLIENT_ID: ${googleDriveClientId("ios")}`,
    );
    for (const other of ["desktop", "android"]) {
      expect(project).not.toContain(googleDriveClientId(other));
    }
    expect(project).not.toContain("GOCSPX-");
  });

  it("treats a platform with no configured client as having no id", () => {
    expect(
      googleDriveClientId("android", { "google-drive": { desktop: "d" } }),
    ).toBe("");
    expect(
      googleDriveClientId("desktop", { "google-drive": { desktop: "  d  " } }),
    ).toBe("d");
  });

  it("hands the desktop client id and secret to the native build", () => {
    const google = readOAuthClients()["google-drive"];
    expect(nativeOAuthEnv(readOAuthClients(), {})).toEqual({
      ISCT_GOOGLE_DESKTOP_CLIENT_ID: google.desktop,
      ISCT_GOOGLE_DESKTOP_CLIENT_SECRET: google["desktop-secret"],
    });
  });

  it("lets an already-set environment credential override the committed one", () => {
    const merged = nativeOAuthEnv(readOAuthClients(), {
      ISCT_GOOGLE_DESKTOP_CLIENT_ID: "ci-client-id",
      ISCT_GOOGLE_DESKTOP_CLIENT_SECRET: "ci-secret",
    });
    expect(merged.ISCT_GOOGLE_DESKTOP_CLIENT_ID).toBe("ci-client-id");
    expect(merged.ISCT_GOOGLE_DESKTOP_CLIENT_SECRET).toBe("ci-secret");
  });
});

describe("design tokens", () => {
  it("keeps every committed platform output in step with design/tokens", async () => {
    expect(await staleOutputs()).toEqual([]);
  }, 30_000);
});

describe("mobile Markdown page", () => {
  it("keeps the committed resources/markdown-viewer in step with its source", async () => {
    const { build } = await import("vite");
    const root = repositoryRoot;
    const out = mkdtempSync(path.join(os.tmpdir(), "isct-markdown-viewer-"));
    const previous = process.env.ISCT_MARKDOWN_VIEWER_OUT;
    process.env.ISCT_MARKDOWN_VIEWER_OUT = out;
    try {
      await build({
        configFile: path.join(
          root,
          "apps/desktop/vite.markdown-viewer.config.ts",
        ),
        logLevel: "silent",
      });
      const names = [
        "markdown-viewer.html",
        "markdown-viewer.js",
        "markdown-viewer.css",
      ];
      const stale = [];
      for (const name of names) {
        const fresh = readFileSync(path.join(out, name), "utf8");
        const committedPath = path.join(
          root,
          "resources/markdown-viewer",
          name,
        );
        const committed = existsSync(committedPath)
          ? readFileSync(committedPath, "utf8")
          : null;
        if (
          fresh.replaceAll("\r\n", "\n") !== committed?.replaceAll("\r\n", "\n")
        )
          stale.push(name);
      }
      // Run `yarn markdown-viewer` and commit the result.
      expect(stale).toEqual([]);
    } finally {
      if (previous === undefined) delete process.env.ISCT_MARKDOWN_VIEWER_OUT;
      else process.env.ISCT_MARKDOWN_VIEWER_OUT = previous;
      rmSync(out, { recursive: true, force: true });
    }
  }, 60_000);
});

// The manual acceptance table records behaviour CI cannot reach. Its results
// are supplied by a person or an agent, so what is enforced here is the
// structure: that the table is well formed, that the rendered document matches
// its source, and that the staleness rule actually fires.
describe("manual acceptance table", () => {
  const source = path.join(
    repositoryRoot,
    "docs/verification/manual-checks.yaml",
  );
  const rendered = path.join(
    repositoryRoot,
    "docs/verification/manual-acceptance.md",
  );
  const load = () => parseYaml(readRepoFile(rel(source)));

  it("is well formed: every step has a reason, persona and observable result", () => {
    expect(validate(load())).toEqual([]);
  });

  it("keeps the rendered document in step with the YAML it is generated from", () => {
    // Git may check out CRLF on Windows; line endings do not change it.
    expect(readRepoFile(rel(rendered)).replaceAll("\r\n", "\n")).toBe(
      render(load(), { compute: true, skipPending: true }),
    );
  });

  it("rejects a step whose reason is missing, because it hides what it checks", () => {
    const doc = load();
    delete doc.checks[0].steps[0].reason;
    expect(validate(doc)).toContainEqual(
      expect.stringContaining("step 1 has no reason"),
    );
  });

  it("rejects a check that covers only test files, which belongs in tests/", () => {
    const doc = load();
    doc.checks[0].covers = ["apps/desktop/tests/**"];
    expect(validate(doc)).toContainEqual(
      expect.stringContaining("automate it instead"),
    );
  });

  it("rejects a recorded result that carries no evidence", () => {
    const doc = load();
    delete doc.checks.find((check) => check.verified).verified.evidence;
    expect(validate(doc)).toContainEqual(
      expect.stringContaining("must record evidence"),
    );
  });

  it("distinguishes a check invalidated by a change from one never run", () => {
    // A result recorded before the paths it covers last changed is
    // invalidated; a check with no result at all is a gap, not a regression.
    const never = { id: "X", covers: ["README.md"], verified: null };
    expect(invalidated(never, { skipPending: true })).toEqual([]);
    expect(gap(never)).toBe("never verified");

    const stale = {
      id: "Y",
      covers: ["README.md"],
      verified: { commit: "0000000000000000000000000000000000000000" },
    };
    expect(invalidated(stale, { skipPending: true })).toContainEqual(
      expect.stringContaining("changed after"),
    );
    expect(gap(stale)).toBeUndefined();
  });

  it("builds a run sheet that states the persona and why each step exists", () => {
    const doc = load();
    const check = doc.checks.find(({ id }) => id === "SCHOOL-SIGNIN-SCIENCE");
    const persona = doc.personas.find(({ id }) => id === check.persona);
    const sheet = runSheet(doc, check.id);
    expect(sheet).toContain(persona.label);
    expect(sheet).toContain("Adopt this persona completely");
    for (const step of check.steps) {
      expect(sheet).toContain(step.reason.trim());
    }
    expect(sheet).toContain("--result <pass|fail|unreached>");
  });
});

describe("release publication", () => {
  it("rejects a prerelease tag at the stable release gate", () => {
    const result = spawnSync(
      "bash",
      ["scripts/release/verify-candidate.sh", "tag-commit", "v1.0.0-rc.4"],
      { cwd: repositoryRoot, encoding: "utf8" },
    );
    expect(result.status, result.stderr).toBe(1);
    expect(result.stderr).toContain("Expected an existing vX.Y.Z release tag");
  });

  it("requires all packages on ready release PRs and keeps signing out of drafts and forks", () => {
    const { jobs } = parseYaml(
      readRepoFile(".github/workflows/platform-checks.yml"),
    );
    const route = jobs.route.steps.find((step) => step.id === "route").run;
    const dir = mkdtempSync(path.join(os.tmpdir(), "isct-route-"));
    try {
      const sha = spawnSync("git", ["rev-parse", "HEAD"], {
        cwd: repositoryRoot,
        encoding: "utf8",
      }).stdout.trim();
      const plan = (env) =>
        spawnSync("bash", ["-e", "-o", "pipefail", "-c", route], {
          cwd: repositoryRoot,
          encoding: "utf8",
          env: {
            ...process.env,
            GITHUB_EVENT_NAME: "pull_request",
            GITHUB_SHA: sha,
            GH_REPO: "example/app",
            GITHUB_OUTPUT: path.join(dir, "plan"),
            RUNNER_TEMP: dir,
            BRANCH: "7/merge",
            PR_HEAD: "release/1.2.3",
            PR_HEAD_REPO: "example/app",
            PR_HEAD_SHA: sha,
            PR_BASE: "main",
            PR_DRAFT: "false",
            ...env,
          },
        });
      const ready = plan({});
      expect(ready.status, ready.stderr).toBe(0);
      const outputs = Object.fromEntries(
        readFileSync(path.join(dir, "plan"), "utf8")
          .trim()
          .split("\n")
          .map((line) => line.split("=")),
      );
      expect(outputs).toMatchObject({
        release: "true",
        "native-ios": "true",
        "native-android": "true",
        "campus-map": "true",
      });
      const gate = (release) => {
        const checks = { route: { result: "success", outputs } };
        for (const name of jobs.result.needs.filter((key) => key !== "route")) {
          checks[name] = {
            result: outputs[name] === "true" ? "success" : "skipped",
          };
        }
        checks.release.result = release;
        return spawnSync("bash", ["-c", jobs.result.steps[0].run], {
          env: { ...process.env, CHECKS: JSON.stringify(checks) },
        }).status;
      };
      expect(gate("success")).toBe(0);
      expect(gate("skipped")).toBe(1);
      expect(gate("failure")).toBe(1);
      expect(plan({ PR_HEAD_REPO: "fork/app" }).status).toBe(1);
      for (const change of [{ PR_DRAFT: "true" }, { PR_HEAD: "fix/bug" }]) {
        writeFileSync(path.join(dir, "plan"), "");
        const quick = plan(change);
        expect(quick.status, quick.stderr).toBe(0);
        expect(readFileSync(path.join(dir, "plan"), "utf8")).not.toContain(
          "release=true",
        );
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("dispatches Android from main for the update publisher while pinning the same release packages", () => {
    const { start } = parseYaml(
      readRepoFile(".github/workflows/promote-release.yml"),
    ).jobs;
    for (const { workflow, inputs } of start.strategy.matrix.include) {
      // Exercise the actual dispatch step without starting a live publication.
      const result = spawnSync(
        "bash",
        [
          "-eo",
          "pipefail",
          "-c",
          `
        gh() { jq --arg ref "$5" --arg workflow "$3" '. + {$ref, $workflow}'; }
        ${start.steps[0].run}
      `,
        ],
        {
          encoding: "utf8",
          env: {
            ...process.env,
            WORKFLOW: workflow,
            INPUTS: inputs,
            SOURCE_RUN_ID: "41",
            RELEASE_TAG: "v1.2.3",
            KIND: "refresh",
          },
        },
      );
      expect(result.status, result.stderr).toBe(0);
      const dispatch = JSON.parse(result.stdout);
      expect(dispatch).toMatchObject({ workflow, source_run_id: "41" });
      if (workflow === "android-release.yml") {
        expect(dispatch).toMatchObject({ ref: "main", release_tag: "v1.2.3" });
      } else {
        expect(dispatch.ref).toBe("v1.2.3");
        if (workflow === "desktop-release.yml")
          expect(dispatch.replace_existing).toBe("true");
      }
    }
  });

  it("publishes only the selected candidate with a matching tree and all distribution packages", () => {
    const dir = mkdtempSync(path.join(os.tmpdir(), "isct-candidate-"));
    try {
      // The GitHub API has no offline mode. Drive the real gate with only
      // the external gh responses substituted, including a newer run.
      writeFileSync(
        path.join(dir, "gh"),
        `#!/bin/sh
case "$2" in
  */git/ref/tags/*) echo "$TAG_OBJECT" ;;
  */commits/*/pulls) echo "$PULLS" ;;
  */compare/*) echo "$BEHIND" ;;
  */git/commits/*) echo "$CANDIDATE_TREE" ;;
  */actions/workflows/platform-checks.yml/runs) echo "$RUNS" ;;
  */pulls/7) echo "$PULLS" | jq '.[0]' ;;
  -H) echo "$PREVIOUS" ;;
  view) echo "$RELEASE" ;;
  */actions/runs/41/artifacts\?*) echo "$PACKAGES" ;;
  *) exit 1 ;;
esac
`,
        { mode: 0o755 },
      );
      const git = (ref) =>
        spawnSync("git", ["rev-parse", ref], {
          cwd: repositoryRoot,
          encoding: "utf8",
        }).stdout.trim();
      const tag = git("HEAD");
      const candidate = "a".repeat(40);
      const repo = { full_name: "example/app" };
      const run = {
        head_sha: candidate,
        head_branch: "release/1.2.3",
        head_repository: repo,
        event: "pull_request",
        display_title: "PR #7 Ready → main · maintainer: Release 1.2.3",
        conclusion: "success",
      };
      const packages = [
        "desktop-aarch64-apple-darwin",
        "desktop-x86_64-apple-darwin",
        "desktop-x86_64-pc-windows-msvc",
        "android-apk",
        "android-r8-mapping-1.2.3",
        "ios-ipa",
        "ios-dsyms",
      ].map((name) => ({
        name,
        expired: false,
        size_in_bytes: 42,
        digest: "sha256:" + "c".repeat(64),
      }));
      const verify = (overrides = {}, args = ["packages", "v1.2.3", tag]) =>
        spawnSync("bash", ["scripts/release/verify-candidate.sh", ...args], {
          cwd: repositoryRoot,
          encoding: "utf8",
          env: {
            ...process.env,
            PATH: dir + path.delimiter + process.env.PATH,
            GH_REPO: repo.full_name,
            SOURCE_RUN_ID: "41",
            TAG_OBJECT: JSON.stringify({ type: "commit", sha: tag }),
            PULLS: JSON.stringify([
              {
                number: 7,
                merged_at: "2026-01-01",
                merge_commit_sha: tag,
                base: { ref: "main" },
                head: { repo, ref: run.head_branch, sha: candidate },
              },
            ]),
            PREVIOUS: JSON.stringify({ version: "1.2.3" }),
            RELEASE: JSON.stringify({ isDraft: false, isPrerelease: false }),
            CANDIDATE_TREE: git("HEAD^{tree}"),
            RUNS: JSON.stringify({
              workflow_runs: [
                { ...run, id: 42 },
                { ...run, id: 41 },
              ],
            }),
            PACKAGES: JSON.stringify({ artifacts: packages }),
            ...overrides,
          },
        });
      const selected = verify();
      expect(selected.status, selected.stderr).toBe(0);
      expect(selected.stdout.trim()).toBe("41");
      expect(verify({ CANDIDATE_TREE: "different" }).stderr).toContain(
        "Merged source differs",
      );
      expect(verify({ SOURCE_RUN_ID: "99" }).stderr).toContain(
        "No matching successful",
      );
      for (const change of [
        { event: "workflow_dispatch" },
        { display_title: "PR #7 Draft → main · maintainer: Release 1.2.3" },
        { display_title: "PR #8 Ready → main · maintainer: Release 1.2.3" },
        { head_repository: { full_name: "fork/app" } },
        { head_sha: tag },
        { head_branch: "main" },
        { conclusion: "failure" },
      ]) {
        expect(
          verify({
            RUNS: JSON.stringify({
              workflow_runs: [{ ...run, id: 41, ...change }],
            }),
          }).stderr,
        ).toContain("No matching successful");
      }
      expect(verify({ PULLS: "[]" }).stderr).toContain(
        "Missing merged release PR",
      );
      const queue = ["queue", "gh-readonly-queue/main/pr-7-base", tag];
      const queued = verify({}, queue);
      expect(queued.status, queued.stderr).toBe(0);
      expect(verify({ CANDIDATE_TREE: "changed" }, queue).status).toBe(1);
      // The queue leaves out only the macOS and iOS jobs, and only for a PR
      // whose own run passed on the queued source.
      const { route } = parseYaml(
        readRepoFile(".github/workflows/platform-checks.yml"),
      ).jobs;
      const step = route.steps.find(({ id }) => id === "route").run;
      const root = spawnSync("git", ["rev-list", "--max-parents=0", "HEAD"], {
        cwd: repositoryRoot,
        encoding: "utf8",
      })
        .stdout.trim()
        .split("\n")[0];
      const queuedJobs = (overrides = {}, change = {}) => {
        writeFileSync(path.join(dir, "plan"), "");
        const result = spawnSync("bash", ["-eo", "pipefail", "-c", step], {
          cwd: repositoryRoot,
          encoding: "utf8",
          env: {
            ...process.env,
            PATH: dir + path.delimiter + process.env.PATH,
            GH_REPO: repo.full_name,
            GITHUB_EVENT_NAME: "merge_group",
            GITHUB_SHA: tag,
            GITHUB_OUTPUT: path.join(dir, "plan"),
            RUNNER_TEMP: dir,
            BRANCH: "gh-readonly-queue/main/pr-7-base",
            MERGE_GROUP_BASE: root,
            PULLS: JSON.stringify([
              { head: { repo, ref: "fix/bug", sha: candidate } },
            ]),
            CANDIDATE_TREE: git("HEAD^{tree}"),
            BEHIND: "0",
            RUNS: JSON.stringify({
              workflow_runs: [
                { ...run, id: 41, head_branch: "fix/bug", ...change },
              ],
            }),
            ...overrides,
          },
        });
        expect(result.status, result.stderr).toBe(0);
        return readFileSync(path.join(dir, "plan"), "utf8");
      };
      const all = queuedJobs({ BEHIND: "1" });
      expect(all).toMatch(/^apple=true$/m);
      expect(all).toMatch(/^ios-types=true$/m);
      expect(queuedJobs()).toBe(
        all
          .replace("apple=true", "apple=false")
          .replace("ios-types=true", "ios-types=false"),
      );
      const draft = "PR #7 Draft → main · maintainer: Fix a bug";
      expect(queuedJobs({ CANDIDATE_TREE: "changed" })).toBe(all);
      expect(queuedJobs({ RUNS: "" })).toBe(all);
      expect(queuedJobs({}, { display_title: draft })).toBe(all);
      // A refresh only prepares App Store metadata. A retry after the tag
      // moved must reach the same decision from the original main parent.
      const kind = (version, overrides = {}) =>
        verify(overrides, ["kind", version, candidate]);
      expect(kind("1.2.10").stdout.trim()).toBe("initial");
      expect(kind("1.2.3").stdout.trim()).toBe("refresh");
      expect(kind("1.2.2").stderr).toContain("Cannot release");
      expect(kind("1.2.3", { RELEASE: '{"isDraft":true}' }).stderr).toContain(
        "published stable release",
      );
      packages[0].expired = true;
      packages[1].digest = "";
      packages.pop();
      expect(verify({}, queue).stderr).toContain("expired candidate packages");
      expect(verify().stderr).toMatch(
        /desktop-aarch64.*desktop-x86_64.*ios-dsyms/,
      );
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  // Publication reuses the early draft, or creates it if it is missing.
  it.each([false, true])(
    "publishes a stable release as the latest one (early draft: %s)",
    (earlyDraft) => {
      const tag = "v1.0.0";
      const workflow = parseYaml(
        readRepoFile(".github/workflows/desktop-release.yml"),
      );
      const script = workflow.jobs.publish.steps.find(
        (step) =>
          step.name === "Write the notes, upload and publish the release",
      ).run;
      const updaterScript = workflow.jobs.publish.steps.find(
        (step) => step.name === "Publish machine-only Mac update packages",
      ).run;
      const dir = mkdtempSync(path.join(os.tmpdir(), "isct-release-"));
      try {
        mkdirSync(path.join(dir, "docs/releases"), { recursive: true });
        writeFileSync(
          path.join(dir, "docs/releases", `${tag.slice(1)}.md`),
          "Reviewed release notes for this version.\n",
        );
        mkdirSync(path.join(dir, "updater-assets"));
        writeFileSync(
          path.join(dir, "updater-assets/fixture.app.tar.gz"),
          "test update",
        );
        // GitHub has no offline publication mode. Keep the shipped shell script
        // real, replacing only the external CLI so this test never publishes.
        writeFileSync(
          path.join(dir, "gh"),
          String.raw`#!/usr/bin/env node
const fs = require('node:fs');
const args = process.argv.slice(2);
fs.appendFileSync(process.env.GH_CALL_LOG, JSON.stringify(args) + '\n');
if (args[0] === 'release' && args[1] === 'view') {
  if (args[2] !== process.env.EARLY_DRAFT) process.exit(1);
  console.log('true');
}
`,
          { mode: 0o755 },
        );
        const log = path.join(dir, "calls.jsonl");
        const result = spawnSync(
          "bash",
          ["-c", `${updaterScript}\n${script}`],
          {
            cwd: dir,
            encoding: "utf8",
            env: {
              ...process.env,
              PATH: `${dir}${path.delimiter}${process.env.PATH}`,
              GH_CALL_LOG: log,
              EARLY_DRAFT: earlyDraft ? tag : "",
              RELEASE_TAG: tag,
              GH_REPO: "example/distribution",
              BUILD_REPO: "example/source",
              SOURCE_SHA: "abc123",
              MACOS_SIGNING_STATUS: "signed-notarized",
              WINDOWS_SIGNING_STATUS: "unsigned",
              REPLACE_EXISTING: "false",
              UPDATER_TAG: "desktop-updates",
            },
          },
        );
        expect(result.status, result.stderr).toBe(0);
        const calls = readFileSync(log, "utf8")
          .trim()
          .split("\n")
          .map((line) => JSON.parse(line));
        const create = calls.find(
          (args) =>
            args[0] === "release" && args[1] === "create" && args[2] === tag,
        );
        const edit = calls.find(
          (args) =>
            args[0] === "release" &&
            args[1] === "edit" &&
            args.includes("--draft=false"),
        );
        const upload = calls.findIndex(
          (args) =>
            args[0] === "release" && args[1] === "upload" && args[2] === tag,
        );
        if (earlyDraft) {
          // The early draft is reused, never duplicated, and its placeholder
          // notes are replaced before anything is published.
          expect(create).toBeUndefined();
          const notesEdit = calls.findIndex(
            (args) =>
              args[0] === "release" &&
              args[1] === "edit" &&
              args.includes("--notes-file"),
          );
          expect(notesEdit).toBeGreaterThanOrEqual(0);
          expect(notesEdit).toBeLessThan(upload);
        } else {
          expect(create).toContain("--draft");
          expect(create).toContain("--prerelease=false");
        }
        expect(edit).toContain("--prerelease=false");
        expect(edit).toContain("--latest=true");
        const updaterCreate = calls.find(
          (args) =>
            args[0] === "release" &&
            args[1] === "create" &&
            args[2] === "desktop-updates",
        );
        expect(updaterCreate).toContain("--prerelease");
        expect(updaterCreate).toContain("--latest=false");
        expect(upload).toBeLessThan(calls.indexOf(edit));
        const notes = readFileSync(path.join(dir, "release-notes.md"), "utf8");
        expect(notes).toContain(
          `IsctCompanion ${tag.slice(1)} desktop release`,
        );
        // The mobile workflows attach their builds after publication; the
        // IPA is for sideloading, the App Store stays the way to install.
        expect(notes).toContain(
          "Android APK and the iPhone/iPad IPA are attached by their release workflows",
        );
        expect(notes).toContain(
          `/releases/download/${tag}/IsctCompanion_${tag.slice(1)}_ios.ipa) to sideload`,
        );
        expect(notes).toContain("Reviewed release notes for this version.");
        expect(notes).toContain(
          `/releases/download/${tag}/IsctCompanion_${tag.slice(1)}_aarch64-apple-darwin.dmg`,
        );
        expect(notes).toContain("Source code archives are for developers");
        // Each platform states its own signing, so a signed Mac build never
        // claims the same for an unsigned Windows installer.
        expect(notes).toContain("notarized by Apple");
        expect(notes).toContain("The Windows installer is unsigned");
      } finally {
        rmSync(dir, { recursive: true, force: true });
      }
    },
  );
});

describe("desktop update distribution", () => {
  it("keeps installers separate from signed update packages and rejects incomplete builds", () => {
    const root = mkdtempSync(path.join(os.tmpdir(), "isct-release-"));
    const put = (name, text) => {
      const dest = path.join(root, name);
      mkdirSync(path.dirname(dest), { recursive: true });
      writeFileSync(dest, text);
    };
    try {
      copyFromRepository(root, [
        ...VERSIONED_FILES,
        "docs/distribution/README.md",
      ]);
      put("apps/desktop/dist/THIRD-PARTY-NOTICES.txt", "Test notices");
      const version = JSON.parse(readRepoFile("package.json")).version;
      put(`docs/releases/${version}.md`, "Reviewed release notes\n");
      const validateTag = (tag) =>
        spawnSync(
          process.execPath,
          [path.join(root, "scripts/desktop/desktop-release.mjs"), "validate"],
          {
            encoding: "utf8",
            env: { ...process.env, GITHUB_REF: `refs/tags/${tag}` },
          },
        );
      expect(validateTag(`v${version}`).status).toBe(0);
      const wrongTag = validateTag("v0.0.0");
      expect(wrongTag.status).not.toBe(0);
      expect(wrongTag.stderr).toContain("Release tag must match app version");
      // The collector packages existing bundles. Native compilation and cryptographic
      // verification belong to Tauri; these bytes are explicitly inert fixtures.
      for (const [target, format, extension, updateFormat, updateExtension] of [
        ["aarch64-apple-darwin", "dmg", ".dmg", "macos", ".app.tar.gz"],
        ["x86_64-apple-darwin", "dmg", ".dmg", "macos", ".app.tar.gz"],
        ["x86_64-pc-windows-msvc", "nsis", ".exe", "nsis", ".exe"],
      ]) {
        put(
          `target/${target}/release/bundle/${format}/fixture${extension}`,
          "test installer",
        );
        const bundle = `target/${target}/release/bundle/${updateFormat}/fixture${updateExtension}`;
        put(bundle, "test update");
        put(`${bundle}.sig`, "test signature");
        const run = () =>
          spawnSync(
            process.execPath,
            [
              path.join(root, "scripts/desktop/desktop-release.mjs"),
              "collect",
              target,
            ],
            {
              encoding: "utf8",
              env: {
                ...process.env,
                GITHUB_REF: "",
                ISCT_UPDATER_PUBLIC_KEY: "test public key",
              },
            },
          );
        expect(run().status).toBe(0);
        const output = path.join(
          root,
          `artifacts/desktop/${target}/IsctCompanion_${version}_${target}${updateExtension}`,
        );
        expect(readFileSync(output, "utf8")).toBe("test update");
        expect(readFileSync(`${output}.sig`, "utf8")).toBe("test signature");
        rmSync(path.join(root, `${bundle}.sig`));
        const missing = run();
        expect(missing.status).not.toBe(0);
        expect(missing.stderr).toContain("missing its signed bundle");
        expect(
          existsSync(path.join(root, "artifacts/desktop", target, "LICENSE")),
        ).toBe(true);
      }
      for (const target of [
        "aarch64-apple-darwin",
        "x86_64-apple-darwin",
        "x86_64-pc-windows-msvc",
      ]) {
        cpSync(
          path.join(root, "artifacts/desktop", target),
          path.join(root, "installers", `desktop-${target}`),
          { recursive: true },
        );
      }
      put(
        "installers/desktop-aarch64-apple-darwin/unrelated-sdk.zip",
        "not an installer",
      );
      const workflow = parseYaml(
        readRepoFile(".github/workflows/desktop-release.yml"),
      );
      const assemble = workflow.jobs.publish.steps.find(
        (step) => step.name === "Assemble public documents and installers",
      ).run;
      const assembleRelease = () =>
        spawnSync("bash", ["-c", assemble], {
          cwd: root,
          encoding: "utf8",
          env: {
            ...process.env,
            GH_REPO: "example/distribution",
            GITHUB_REF: `refs/tags/v${version}`,
            GITHUB_ENV: path.join(root, "github-env"),
            UPDATER_TAG: "desktop-updates",
          },
        });
      const assembled = assembleRelease();
      expect(assembled.status, assembled.stderr + assembled.stdout).toBe(0);
      expect(readdirSync(path.join(root, "release-assets")).sort()).toEqual(
        [
          `IsctCompanion_${version}_aarch64-apple-darwin.dmg`,
          `IsctCompanion_${version}_x86_64-apple-darwin.dmg`,
          `IsctCompanion_${version}_x86_64-pc-windows-msvc.exe`,
          "latest.json",
        ].sort(),
      );
      expect(readdirSync(path.join(root, "updater-assets")).sort()).toEqual(
        [
          `IsctCompanion_${version}_aarch64-apple-darwin.app.tar.gz`,
          `IsctCompanion_${version}_x86_64-apple-darwin.app.tar.gz`,
        ].sort(),
      );
      const manifest = JSON.parse(
        readFileSync(path.join(root, "release-assets/latest.json"), "utf8"),
      );
      for (const [platform, update] of Object.entries(manifest.platforms)) {
        expect(update.signature).toBe("test signature");
        expect(update.url).toContain(
          `/releases/download/${platform.startsWith("darwin-") ? "desktop-updates" : `v${version}`}/`,
        );
        const asset = path.basename(new URL(update.url).pathname);
        expect(
          existsSync(
            path.join(
              root,
              platform.startsWith("darwin-")
                ? "updater-assets"
                : "release-assets",
              asset,
            ),
          ),
        ).toBe(true);
      }
      rmSync(
        path.join(
          root,
          "installers/desktop-x86_64-pc-windows-msvc",
          `IsctCompanion_${version}_x86_64-pc-windows-msvc.exe.sig`,
        ),
      );
      for (const directory of [
        "public-files",
        "release-assets",
        "updater-assets",
      ])
        rmSync(path.join(root, directory), { recursive: true });
      // Without all three signed updates no manifest is written and the
      // release is not assembled: the app learns of a release from it alone.
      expect(assembleRelease().status).not.toBe(0);
      expect(existsSync(path.join(root, "release-assets/latest.json"))).toBe(
        false,
      );
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("release version bump", () => {
  it("moves every place the release validates, refusing a stale or half-bumped version", () => {
    const root = mkdtempSync(path.join(os.tmpdir(), "isct-bump-"));
    const git = (...args) =>
      spawnSync("git", args, { cwd: root, encoding: "utf8" });
    try {
      copyFromRepository(root, [
        ...VERSIONED_FILES,
        "scripts/release/bump.mjs",
      ]);
      const version = JSON.parse(readRepoFile("package.json")).version;
      git("init", "-q");
      git("add", ".");
      git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "x");
      git("tag", `v${version}`);
      const bump = (next) =>
        spawnSync(
          process.execPath,
          [path.join(root, "scripts/release/bump.mjs"), next],
          { encoding: "utf8" },
        );

      expect(bump(version).stderr).toContain(`not newer than the current`);
      // 1.1.7 shipped its first commit with Cargo.lock left behind: a place out
      // of step stops the bump and is named.
      const lock = path.join(root, "Cargo.lock");
      const locked = readFileSync(lock, "utf8");
      writeFileSync(
        lock,
        locked.replace(
          /(name = "isct-companion"\r?\nversion = ")[^"]+/,
          "$10.0.1",
        ),
      );
      const halfBumped = bump("99.0.0");
      expect(halfBumped.status).not.toBe(0);
      expect(halfBumped.stderr).toContain("Cargo.lock");
      writeFileSync(lock, locked);

      expect(bump("99.0.0").status).toBe(0);
      expect(new Set(readVersions(root).map((place) => place.version))).toEqual(
        new Set(["99.0.0"]),
      );
      const validate = spawnSync(
        process.execPath,
        [path.join(root, "scripts/desktop/desktop-release.mjs"), "validate"],
        { encoding: "utf8", env: { ...process.env, GITHUB_REF: "" } },
      );
      expect(validate.stderr).toBe("");
      expect(validate.status).toBe(0);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("code quality audit", () => {
  // Rankings by nesting are only useful if a flat `else if` chain reads as flat;
  // the Rust, Swift and Kotlin parsers apply the same rule.
  it("counts an else-if chain as one level and nested ifs as several", () => {
    const source = `
      function chain(x) {
        if (x === 1) return 1;
        else if (x === 2) return 2;
        else if (x === 3) return 3;
        else return 0;
      }
      function deep(x) {
        if (x > 0) { if (x > 1) { if (x > 2) return 3; } }
        return 0;
      }
      const inline = (items) => items.map((item) => (item ? 1 : 0));`;
    const rows = tsFunctionRows(
      parseTs(source, { sourceType: "module", plugins: ["typescript"] }),
      "probe.ts",
    );
    const metrics = Object.fromEntries(
      rows.map(({ name, branches, nesting }) => [name, { branches, nesting }]),
    );
    expect(metrics).toEqual({
      chain: { branches: 3, nesting: 1 },
      deep: { branches: 3, nesting: 3 },
      // The anonymous callback has no row of its own; its branch is its caller's.
      inline: { branches: 1, nesting: 1 },
    });
  });
});
