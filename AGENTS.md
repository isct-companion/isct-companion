# Agent guidelines

Rules for any coding agent (Codex, Claude Code, …) working in this repository.

## 1. Use existing libraries before writing your own

If a dependency already in the project, or a well-maintained library, solves
the problem, use it instead of hand-rolling an equivalent. Examples: routing is
react-router, notifications are Radix Toast, page keep-alive is
React's `<Activity>`, UI text goes through i18next. Write custom code only when
no suitable library exists, and say why in a short comment.

## 2. Extract shared logic behind one interface

When two places (desktop and mobile, iOS and Android, two pages) need the same
behaviour, put it in one module with one interface and let each side call it.
Do not copy the logic. Example: `app_school::session` signs in
over HTTP for every platform, and `app_school::browser` decides
when a school page recovers, for every school-web host.

For UI, the same applies to visual values: use the role tokens from
`design/tokens`, not raw colours, radii or spacing, and one component per UI
pattern. [docs/code-quality.md](docs/code-quality.md) spells out the token,
shared-UI and logic-placement rules and the review checklist; follow it when
writing code and when reviewing it. Before reporting a change as done or
committing it, go through that checklist against the change's diff (every
shell, not only the desktop frontend) and name in the report what each item
found, fixed or left.

Use `yarn quality:audit` to gather source locations for style literals and
token reuse, function boundaries, and file organization. Use `--changed` for
a branch review or `--scope <path-fragment>` for a feature review. The scanner
overwrites the ignored `.quality-audit/` reports on each run. Confirm the role
of each value, the shared behavior, and the intended owner before reporting a
finding. [Scanner setup and options](scripts/checks/code-quality/README.md)

A UI change lands on all four platforms by default. A change to what a screen
shows or how it behaves on desktop makes the same change in the iOS and
Android shells in the same change, and the other way round. The exceptions
are a feature a slotledger decision keeps on some platforms (for example
`approach/course-editing-desktop-only`, `approach/settings-layering`) and
behaviour that exists on only one platform (the desktop webview's own
right-click menu). The report names which shells changed and why any did not.

## 3. Isolate native differences at compile time, not with runtime checks

Behaviour that differs because of the native platform is separated in source
at build time, like `#ifdef`: Rust `#[cfg(...)]` (`target_os`, `matrix_ocr`),
per-platform files (`notifications_macos.rs`, `school_webkit/mod.rs`), separate
native apps (`apps/ios`, `apps/android`), and the values the binary injects at startup (`__ISCT_COMPANION_NATIVE_TARGET__`,
`__ISCT_COMPANION_NATIVE_OS__`, read via `nativeOs()`). Never detect the
platform at runtime from `navigator.userAgent`, `navigator.platform`, touch
points or similar heuristics.

The same holds for anything else a platform fixes in advance:

- Code only one platform runs is compiled only there, including protocol
  clients and their fallbacks. A fallback for another OS's behaviour is dead
  code.
- One executable per role. A program must not work out at runtime which of
  several jobs it was started for, from `argv[0]`, a subcommand or its
  environment. Build each role as its own binary.
- A platform's own paths and tools are `cfg` constants. Do not check whether
  files exist, walk a candidate list, or try another OS's paths. Ask the system
  at runtime only for what really varies within one platform (the layout a
  service reports about itself, software the person installed). When the
  answer is missing, fail with a clear error instead of guessing.

The product targets are macOS (Apple silicon and Intel), Windows 10 and later
on x64 (`x86_64-pc-windows-msvc`), iOS/iPadOS and Android arm64-v8a only.
Linux, HarmonyOS, 32-bit Windows, Windows on Arm, Windows before 10, 32-bit
Android (armeabi-v7a) and Android x86/x86_64 are not supported: do not add
branches, dependencies, fallbacks or checks for them. A runtime check between
supported Windows versions is fine only for what really differs among them
(Windows 11's Mica). Linux stays only as a build host (CI runners, NDK
host tools, model training), and `--with-emulator` and the x86_64 SDK smoke stay
as CI infrastructure on x86_64 runners, not a product target. The desktop crate
refuses to compile for any other system.

Diagnostics written to chase one problem are temporary: add them locally,
remove them before committing, and add them again if the problem returns.
A diagnostic is kept only by a deliberate decision, for a use that recurs, and
then follows the same compile-time rule. A probe that
observes ordinary use requires an explicit development build option. Gate its
event producers, state, listeners, IPC, frontend imports and tool registration
together. Ordinary builds pay for product behavior. An on-demand tool may
read data that a shipping product feature already maintains.

Allowed exceptions:

- iOS vs iPadOS. One iOS binary runs on both, so telling them apart at runtime
  is fine.
- Layout by size. Adapting a layout to the window or pane size (CSS media
  queries, an element's measured width) is a layout decision, not native
  behaviour. The desktop TS frontend serves only the desktop app: there is no
  phone layout to switch to, and iOS and Android are their own native apps.

## 4. Consolidate domain logic and state in Rust

[Core's crates](docs/development.md#where-core-code-goes) own domain
decisions, mutations and read models. Shells render, forward intents and
implement platform ports; they do not maintain parallel business state
machines. Keep platform handles out of core and use compile-time platform
adapters. The contracts are decisions in slotledger
(`goal/core-decides-shells-render` and the `approach/` keys that build on it).

New public core/FFI boundaries use typed errors. Remove non-test panic paths
as modules migrate; enable `clippy::unwrap_used`, `expect_used` and `panic`
denies for the completed core/FFI boundary. Release profiles use unwind, which
alone is not crash recovery.

Core schedules background duties, including business retries and recovery,
through `PlanEngine`. Each shell reports lifecycle facts and arms one timer
for Core's `WakeDirective` (`approach/core-deadline-plan`). Views own their
display clocks and debounce. A view can wait locally until the next change
time supplied by Core. Query libraries and native I/O own the waits and
cancellation specific to their operations.
Bounded task waits require explicit ownership and shutdown semantics. Expose
coarse services through FFI, with correlated callbacks and snapshot recovery.

Preserve active desktop behaviour and stored-data compatibility at each tested
checkpoint, then commit. Remove superseded implementations and state owners;
record production-code reduction separately from tests and generated code.

## 5. Keep every test in one place, and pick the layer before writing it

All JavaScript/TypeScript tests live under `apps/desktop/tests/`, grouped by the behaviour
they protect. Do not add a `*.test.ts(x)` beside the module it exercises, and do
not add a suite for a new file. Read `apps/desktop/tests/README.md` before writing one: it
lists the suites, the shared harness, and the rule that `unit/` never mounts a
React component while `e2e/` mounts the real shell over a scripted host.

Rust test code lives in `src/tests/` for each crate. A test module stays a child
of the module it tests — that is what keeps private items reachable — but the
file itself lives in that one folder.

Prefer the real thing over a mock: a suite that replaces the code under test
with a mock proves nothing about the app. Reach for the harness first, and mock
only a dependency with no headless mode, with a comment saying why.

Never build hand-made fake data, fixtures or mocks of school pages or Isct-Data
files: verify against real data. Checks on the data itself (format, references,
coverage) live in the repository that holds it, Isct-Data, as Python scripts.

Then decide whether the behaviour belongs in a test at all:

- Automatable and cheap to run every commit: put it in `apps/desktop/tests/unit`
  or `apps/desktop/tests/e2e`.
- Reserve `docs/verification/manual-checks.yaml` for persistent failures with
  serious consequences that ordinary use can miss and automated tests cannot
  reliably expose. In `why_manual`, explain all three. Name the persona, the
  reason for each step and where to observe the outcome. Run
  `yarn verify:manual stale` to see which checks a change invalidated.
- Try visible, low-impact behaviour once during development, even when it
  requires a real device, account or campus network. Leave it out of the
  manual checklist and e2e suite. Test domain logic at its owning layer when
  it protects a distinct failure.

One-time migration, refactor cutover, and upgrade acceptance checks do not enter
the long-lasting manual checklist. Remind the user to perform them in the
current conversation; retain checks for ongoing product risks.

A check whose covered paths are all already exercised by the suites is rejected,
and so is a step with no reason: "the manual table" must not become the place
where hard tests go to be forgotten.

## 6. A new test has to earn its place, and an old one has to keep it

Tests are a cost that compounds, and a suite that only grows stops being read.
Before adding a case, name the behaviour it protects and the bug it would catch.
If an existing case already covers that behaviour, extend it rather than adding a
sibling; if nothing covers it, add it.

The same bar removes:

- A test whose body says nothing beyond the line it calls: one `assert_eq!` over
  an inline literal, a getter round-trip, a constant restated. Delete it.
- A test a sibling already covers, in the same file, crate or suite. Fold in
  whatever it asserted that the survivor does not, then delete it.

Every removal needs a named survivor, or the statement that nothing covered it
and it asserted only a literal. If you cannot point at one of those, keep the
test and say why in your report. Dropping an assertion you cannot justify is
worse than keeping a redundant one.

Two things this is not. It is not licence to delete a boundary case, a rejection
path or a safety invariant because it looks small — an ignored test that needs a
private image is not redundant with a synthetic one. And it is not compression
for its own sake: consolidating a scattered suite into fewer, larger files will
usually add lines while raising coverage, and that is the intended outcome. The
thing to drive down is the number of places a reader has to look, not the number
of assertions.

## 7. Keep project state in slotledger only

Lasting decisions and handovers live in slotledger, through its MCP tools (set
up with `npx slotledger init`; usage in `.claude/skills/slotledger/SKILL.md`).
Record a lasting decision with `record`; hand unfinished work over with
`handover` only when the user calls it a handover. Plans, progress and run
results are not recorded there. Do not write handoff, PLAN, TODO or notes
files, including notes between sessions, and do not keep project state in agent
memory (Claude's auto memory, Codex memories). Git shares the compiled tables,
`.project/layout.json` and `.project/compiled.json`; the log
`.project/events.jsonl` and `STATUS.md`, generated from it, stay on each
machine. Never edit the log by hand.

## 8. Preserve human authorship when squashing

Every squash merge must preserve attribution for all human contributors
in the squashed commits: collect their commit authors and existing human
`Co-authored-by` trailers, deduplicate them, and include everyone other than
the final commit's author as `Co-authored-by: Name <email>` trailers in the
final commit message. Preserve their recorded identities; use an email
associated with their GitHub account (including their GitHub no-reply
address), and never invent an email. Verify the final message before merging
or pushing; do not rely on the squash interface to preserve attribution.

Use the repository's configured git author as is. Never add a
`Co-authored-by` trailer for an AI (Claude, Codex, …) or any other AI
attribution line to commit messages or PR descriptions.

## 9. Keep branches purposeful, scoped and tidy

1. **Local by default, push with intent**: keep exploratory work, trials and
   AI-split subtasks on local branches or worktrees. Push to `origin` only when
   backing up work, handing off across machines (e.g. macOS/iOS ↔ Windows/Android),
   or preparing a pull request. Never silently open PRs directly against `main`.
2. **Distinguish temporary branches from PR branches**:
   - **Short-lived / temporary / AI subtask branches** (not directly bound to a
     long-lived PR): use a tool prefix — `claude/<topic>`, `codex/<topic>`, or
     `antigravity/<topic>`.
   - **PR-bound branches**: do not invent a branch name on your own. Ask the
     user to think through and confirm the branch name and scope using one of
     the standard prefixes:
     - `feat/<topic>` — new user-visible feature or enhancement
     - `fix/<topic>` — bug fix
     - `refactor/<topic>` — behaviour-preserving restructuring
     - `infra/<topic>` — CI/CD, build scripts, repository rules, dev workflow
     - `docs/<topic>` — documentation only
     - `chore/<topic>` — lightweight maintenance (dependencies, labels, slotledger)
     - `release/<x.y.z>` — release candidate
3. **Clean up promptly**: once a branch is merged into `main`, folded into a
   parent feature branch, or abandoned, delete its local branch, worktree and
   remote branch (or prompt the user to confirm deletion) instead of leaving
   stale branches behind.
4. **Guard PR scope without adding friction for humans**:
   - Small fixes in the same module that do not widen the PR's CI footprint can
     stay in the current PR.
   - When an unrelated issue, a change that widens CI (e.g. touching Rust/FFI
     from a frontend-only PR), or a larger independent problem surfaces mid-PR,
     pause and offer the user a low-friction choice: let the agent spin up a
     clean `origin/main` worktree to ship it as its own fast PR (or file a
     GitHub Issue), or explicitly fold it into the current PR.
   - Avoid bundling unrelated features into `combined-batch` mega-PRs. Keep
     in-progress PRs in **Draft** (fast Linux checks only) until ready for
     review, and when a branch depends on an unmerged parent PR, stack it on
     the parent and migrate it after squash merge with
     `git rebase --onto origin/main <old-base> <branch>`. Retargeting a PR does
     not start its checks; the push after the rebase does.
   - Follow `.github/pull_request_template.md` when authoring PR descriptions so
     every PR opens with a concise TL;DR and a verification list. The description
     becomes the squash commit's message, so keep it plain Markdown; CI posts its
     check board as a comment.
