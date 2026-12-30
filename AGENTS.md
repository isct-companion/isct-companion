# Agent guidelines

Rules for any coding agent (Codex, Claude Code, …) working in this repository.

## 1. Use existing libraries before writing your own

Use a dependency already in the project, or a well-maintained library, before
hand-rolling an equivalent: routing is react-router, desktop controls are
Mantine, page keep-alive is React's `<Activity>`, UI text goes through i18next.
Where no library fits, say why in a short comment.

Once a foundation library (UI components, Automerge, …) is chosen, use it
fully. Before writing code around it, read its current API to see how far it
goes, and restructure our side to fit it rather than keeping an older mechanism
beside it. Write only what it cannot do.

## 2. Extract shared logic behind one interface

When two places (desktop and mobile, iOS and Android, two pages) need the same
behaviour, put it in one module with one interface and let each side call it.
For example, `app_school::session` signs in over HTTP for every platform.

For UI, use the role tokens from `design/tokens`, not raw colours, radii or
spacing, and one component per UI pattern. Before committing a change, go
through the review checklist in [docs/code-quality.md](docs/code-quality.md)
against its diff, in every shell, and report what it found, fixed or left.
`yarn quality:audit` ([options](scripts/checks/code-quality/README.md)) lists
places to look at; confirm each before calling it a finding.

A UI change lands on desktop, iOS and Android in the same change. The exceptions
are a feature a slotledger decision keeps on some platforms (for example
`approach/course-editing-desktop-only`, `approach/settings-layering`) and
behaviour only one platform has. Report which shells changed and why any did not.

## 3. Isolate native differences at compile time, not with runtime checks

Separate platform behaviour in source at build time: Rust `#[cfg(...)]`,
per-platform files (`notifications_macos.rs`), the native apps (`apps/ios`,
`apps/android`), and the values the binary injects at startup (`nativeOs()`).
Never detect the platform at runtime from `navigator.userAgent`, touch points or
similar heuristics.

- Code only one platform runs is compiled only there, including protocol
  clients and their fallbacks.
- One executable per role. A program must not work out at runtime which of
  several jobs it was started for.
- A platform's own paths and tools are `cfg` constants: do not probe for files,
  walk a candidate list or try another OS's paths. Ask the system only for what
  varies within one platform, and fail with a clear error when the answer is
  missing.

The product targets are macOS (Apple silicon and Intel), Windows 10 and later
on x64, iOS/iPadOS and Android arm64-v8a. Add no branches, dependencies,
fallbacks or checks for anything else (Linux, HarmonyOS, Windows on Arm, 32-bit
systems, Android x86). Linux and the x86_64 Android emulator are build and CI
infrastructure only.

Diagnostics written to chase one problem are temporary: add them locally, remove
them before committing, and add them again if the problem returns. One is kept
only by a deliberate decision, for a use that recurs, and then all of it (event
producers, state, listeners, IPC, imports) sits behind one development build
option, so ordinary builds do not carry it.

Allowed at runtime: telling iOS from iPadOS (one binary), Windows features that
differ between supported versions (Windows 11's Mica), and adapting a layout to
the window or pane size. The desktop frontend has no phone layout.

## 4. Consolidate domain logic and state in Rust

[Core's crates](docs/development.md#where-core-code-goes) own domain decisions,
mutations and read models. Shells render, forward intents and implement platform
ports; they keep no parallel business state, and Core holds no platform handles.
The contracts are slotledger decisions (`goal/core-decides-shells-render` and
the `approach/` keys that build on it).

- Public core/FFI boundaries use typed errors and do not panic: deny
  `clippy::unwrap_used`, `expect_used` and `panic` there.
- Core schedules background work, retries and recovery through `PlanEngine`; a
  shell reports lifecycle facts and arms one timer for Core's `WakeDirective`
  (`approach/core-deadline-plan`). Views own only their display clocks and
  debounce.
- A task that waits has an owner and a defined shutdown. FFI exposes coarse
  services, with correlated callbacks and snapshot recovery.
- Remove a superseded implementation in the change that replaces it. Data
  stored by released versions must survive an update.

## 5. Keep every test in one place, and pick the layer before writing it

JavaScript/TypeScript tests live under `apps/desktop/tests/`, grouped by
behaviour; read its [README](apps/desktop/tests/README.md) before writing one.
`unit/` never mounts a React component; `e2e/` mounts the real shell. Rust tests
live in each crate's `src/tests/`, as child modules of what they test.

Test against the real thing. Never hand-make school pages or Isct-Data files:
use real data. The scripted host in the harness stands in only for the native
shell, which has no headless mode; mock another dependency only for the same
reason, and say so in a comment. Checks on the data itself live in Isct-Data.

`docs/verification/manual-checks.yaml` is only for lasting risks that meet the
rules at its top. Try visible, low-impact behaviour once during development
instead, and ask the user in the conversation for one-time migration or upgrade
checks.

## 6. A new test has to earn its place, and an old one has to keep it

Before adding a case, name the bug it would catch. If a case already covers that
behaviour, extend it.

Delete a test that only restates the line it calls (a literal, a getter, a
constant), and one a sibling already covers, after folding in what only it
asserted. Name the surviving test for each removal, or say that it asserted only
a literal; otherwise keep it. A boundary case, a rejection path or a safety
invariant is not redundant because it is small.

## 7. Keep project state in slotledger only

Lasting decisions and handovers live in slotledger, through its MCP tools (set
up with `npx slotledger init`; usage in `.claude/skills/slotledger/SKILL.md`).
Record a lasting decision with `record`; use `handover` only when the user calls
it a handover. Do not record plans, progress or run results, write handoff,
PLAN, TODO or notes files, or keep project state in agent memory. Git shares
`.project/layout.json` and `.project/compiled.json`; the log
`.project/events.jsonl` and `STATUS.md` stay on each machine. Never edit the log
by hand.

## 8. Preserve human authorship when squashing

A squash merge credits every human contributor to the squashed commits: collect
the commit authors and existing human `Co-authored-by` trailers, deduplicate
them, and add everyone but the final commit's author as
`Co-authored-by: Name <email>`. Keep recorded identities, use an email linked to
their GitHub account (the no-reply address counts), and never invent one. Check
the final message before merging; do not rely on the squash interface.

Use the repository's configured git author as is. Never add a `Co-authored-by`
trailer for an AI or any other AI attribution to commits or PR descriptions.

## 9. Keep branches purposeful, scoped and tidy

- **Push finished work.** Commit a complete change and push its branch. Ask
  before each push to someone else's PR branch, and before opening a PR.
- **Names.** Temporary and subtask branches use a tool prefix (`claude/<topic>`,
  `codex/<topic>`, `antigravity/<topic>`). For a PR branch, confirm the name and
  scope with the user: `feat/`, `fix/`, `refactor/`, `infra/` (CI, build
  scripts, repository rules), `docs/`, `chore/` or `release/<x.y.z>`.
- **Scope.** Small fixes in the same module stay in the current PR. For an
  unrelated problem, or one that widens the PR's CI, ask the user whether to
  ship it as its own PR from `origin/main` or fold it in.
- **PRs.** Keep one in Draft until it is ready for review, and follow
  `.github/pull_request_template.md`. The description becomes the squash
  commit's message, so keep it plain Markdown. For stacked branches, see
  [CONTRIBUTING.md](CONTRIBUTING.md#make-a-change).
- **Clean up.** Once a branch is merged or abandoned, delete it locally and on
  the remote, with its worktree. Ask first if it holds unmerged work.

## 10. Write code that someone who knows the product can follow

These hold in every language; [docs/code-quality.md](docs/code-quality.md#6-how-code-reads-in-every-language)
spells them out and adds what each language needs.

- A main function reads top to bottom as one complete operation.
- Data has a named type; JSON stays where it enters or leaves.
- Behaviour stands with its data, and operations with the dependency they share.
- Shape the data first, then build the result.
- Leave the simple in place; split the complex where a part has a name of its
  own.
- Plain control flow, without deep nesting or clever expressions.
- Organise files by subject, so a feature's name leads to its code.
- Some repetition is fine; an abstraction has to make the code easier to read.
