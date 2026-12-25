# Development guide

IsctCompanion is a local-first desktop workspace for Science Tokyo schedules,
courses, LMS content and school portals. React renders the interface; the
shared Rust Core owns SQLite, domain rules and mutations, school sessions,
credentials, imports, files, scheduling and cloud synchronization. Tauri supplies
native platform adapters and the desktop MCP transport. The browser build is a read-only preview.

## Development

Requirements: Node.js 22+, Yarn 4 (via Corepack), Rust, curl and the platform dependencies required by
Tauri.

```sh
corepack enable
yarn install --immutable
TAURI_ENV_TARGET_TRIPLE=aarch64-apple-darwin yarn dev  # browser preview on port 4173
yarn desktop:dev     # native app with the Rust backend
```

Production checks and builds:

```sh
node crates/app-core/tests/fixtures/fetch-isct-data.mjs  # verify pinned test inputs
yarn test                              # unit + e2e suites
yarn test:types                        # typecheck the tests
yarn backend:test                      # Rust workspace tests
TAURI_ENV_TARGET_TRIPLE=aarch64-apple-darwin yarn build  # frontend alone, for one target
yarn backend:check
yarn desktop:build
```

See [Isct-Data fixtures](../crates/app-core/tests/fixtures/subscriptions/README.md)
for the test data sources. All JavaScript/TypeScript tests live in one place; see
[apps/desktop/tests/README.md](../apps/desktop/tests/README.md) for the suites, the shared harness, and the
rule that a new test joins an existing suite rather than the file it covers.
Behaviour that cannot be automated — a real school sign-in, a provider consent
screen, a signed bundle, a physical card — is recorded in
[docs/verification/manual-acceptance.md](verification/manual-acceptance.md);
run `yarn verify:manual stale` to see which checks a change invalidated.

If port 4173 is occupied, Vite selects another port. The native development
configuration expects port 4173, so stop the old process before restarting the
desktop app.

### Where Core code goes

| Crate | Responsibility |
| --- | --- |
| `app-rules` | Computes domain results and read models from supplied data and time, and defines the records, addresses and identifiers of the school's data. |
| `app-infra` | Provides the clock, task ownership, durable writes, vault port, HTTP base and embedded web views. |
| `app-local` | Owns SQLite and local files, and writes imported records with their source and version. |
| `app-school` | Signs in, manages sessions, reads, parses and writes school sites, and drives embedded school pages. |
| `app-jobs` | Runs background work through a plan engine concerned only with scheduling. |
| `app-core` | Wires the layers together and handles the person's commands and queries through the `Core` facade. |
| `app-ffi` | Exposes Core to the Swift and Kotlin shells through UniFFI. |
| `tool-matrix` | Reads Matrix cards from camera frames and photos. |
| `tool-vpn` | Defines what the app and the privileged VPN helper say to each other. |
| `tool-vpn-helper` | The helper itself: a root program that holds the campus VPN tunnel on desktop. |
| `tool-printer` | Implements campus printing. |

The desktop entry point, `app-ffi` and `isctcomp` enter through `app-core`.
Dependencies point down from `app-core` through `app-jobs`, `app-local` and
`app-school`, then `app-infra` and `app-rules`. `app-local` and `app-school`
cannot depend on each other. Only `app-local` carries `rusqlite` and runs
SQL. The crates above it decide when something is written and what it means,
and pass its `store::Transaction` back to it without using it themselves;
their tests may open a store file. Rules do no I/O and receive the time as
an argument. The plan engine uses only its own module, `app-rules` and
`app-infra` from the workspace. The compile-time optional tools sit
alongside the layers.

Only the school-to-store-to-page flow for courses, assignments, exams and the
timetable is split by layer. Keep other features together. Cloud sync and
public data belong in `app-jobs`. The exam-share library and campus map belong
in `app-core`.

Declare top-level modules in `lib.rs` in dependency order, lowest first.
Separate declarations by blank lines so rustfmt keeps their order. A module
can use itself and the modules above it. Name each module for its subject or
state and open it with a `//!` sentence stating its scope and limits. Give
each file one responsibility and use sibling modules through the interface
they expose. Run `yarn core:layers` to check the dependency rules, where
SQL stands and where school addresses are spelled. The in-crate check covers
`app-rules` through `app-jobs`.

The school's hosts, entry pages and data domains are named in one file,
`app-rules/src/school/addresses.rs`, the LMS's academic-year path among them.
Every crate and the desktop app use its names; a new address is added there
first. Shells get the ones they need from Core's generated constants.

### The command line

`isctcomp` runs Core without a window: `isctcomp <domain> <action>`, with
JSON answers on stdout and failures, under Core's error codes, on stderr. It
is a program of its own, never part of an app's. The signed Mac app brings one
along ([below](#in-the-mac-app)); on Windows you compile it. Every build gives
the app's version with `--version`: the repository's, or the one the desktop
scripts build with.

```sh
cargo run -p app-core --features cli --bin isctcomp -- --help
cargo run -p app-core --features cli --bin isctcomp -- query today --data <folder>
```

Its commands come from Core's operation registry. A
`WorkspaceQuery` or `WorkspaceIntent` added to Core is one by itself. A new
desktop command or phone SDK method has to be covered by the operation contract
tests, either as an operation or with the reason it is none.
`isctcomp operations` lists every operation with its arguments and
`isctcomp types` the answers' types.

Only one process opens a data folder, so quit the app first; opening one
upgrades it as the app does. Without `--data` a debug build uses the
development app's folder and a release build the installed app's.

#### School accounts

`materials open` gives a course file's path and downloads a file that is not
on this device, which needs the Science Tokyo account. An `isctcomp` you
compile has a login of its own, apart from the app's: its credentials are in
the system vault under `isctcomp`, and what they are in
`app.isctcompanion.cli` in the system's application data folder. Sign in once:

```sh
cargo run -p app-core --features cli --bin isctcomp -- accounts connect
cargo run -p app-core --features cli --bin isctcomp -- materials open --course-id <id> --source <address>
```

`accounts connect` signs in to the Science Tokyo account, for the LMS: it asks
for the username, the password and the OTP setup link or secret at the
terminal. `--profile tokyo-tech` signs in to the Tokyo Tech account, for
教務Web, and asks for the Matrix instead, row by row or pasted whole. Secrets are no arguments, do not show while typed,
and are in no answer or failure. Only the answer `"kind": "connected"` saved
the account: `refused`, `needs-web` and the others are answers too, so check
`kind`, not the exit code. Without an account, or with a refused one,
`materials open` answers `login`. `accounts status` says what is saved and how
each account stands, and `accounts delete --profile <account>` asks before it
signs one out. An operation that asks needs a person at a terminal: with its
input piped or from nowhere, as a script or an agent runs it, it answers
`unavailable` at once instead of asking. File paths in answers are plain
paths, on Windows without `\\?\`.

On macOS the keychain knows a program by its signature, so after a rebuild it
asks whether the new `isctcomp` may read what the last one saved. To keep one
signature, sign each build with your development identity:

```sh
codesign --force --sign "$ISCT_MACOS_DEV_SIGNING_IDENTITY" --identifier app.isctcompanion.cli target/debug/isctcomp
```

#### In the Mac app

The signed app holds an `isctcomp` of its own version at
`Contents/Helpers/isctcomp.app`. It uses the installed app's data and school
accounts, so it needs no `accounts connect`. Link it into a folder on your
`PATH` once; app updates keep the link working:

```sh
ln -s /Applications/IsctCompanion.app/Contents/Helpers/isctcomp.app/Contents/MacOS/isctcomp ~/.local/bin/isctcomp
```

Deleting such an account finishes in the app, which alone can clear its school
websites: `accounts delete` answers `sign-out-incomplete` and the app offers to
finish.

It is compiled with the feature `cli-app-login`. Only a program with the app's
signature and keychain group can read the app's accounts; any other answers
`vault-unavailable`. `scripts/desktop/macos-cli.mjs` builds and signs it with
every bundle that has the release identity: a signed release, or a debug
bundle with `ISCT_MACOS_PROVISIONING_PROFILE` set. An unsigned or development
bundle has none.

`sync refresh` reads the school's data again and returns when it is read.
Deleting workspaces asks at the terminal first, as deleting an account does.
So do `backup import`, `backup apply`, `reset school-caches` and a
`commit update-settings` that changes what AI agents may do. A full reset is
only in the app, which can stop cloud sync first. Handing in is still to come.

To let a script or an AI agent correct many records at once, export them, edit
a copy, and apply the copy with the export beside it:

```sh
isctcomp backup export > /tmp/original.json
cp /tmp/original.json /tmp/edited.json   # edit this one
isctcomp backup preview --original /tmp/original.json --file /tmp/edited.json
isctcomp backup apply --original /tmp/original.json --file /tmp/edited.json
```

`apply` makes only the edits and keeps what the app changed since the export;
when both changed the same field it answers `conflict` and applies nothing.
`backup import` goes back to the whole file instead, so records made after it
are deleted. Quit the app while a command runs: they share the data folder's
lock.

### The development app

`yarn desktop:dev` and a regular `yarn desktop:build --debug` build a separate app, `app.isctcompanion.dev`
("IsctCompanion Dev"). It has its own data folder, single-instance lock,
credential-vault service, course folder (`~/Documents/IsctCompanion Dev`), MCP
port (47833) and Windows print queue (port 24762), so it runs beside the
installed release app and never reads, migrates or deletes the release app's
credentials. It starts with an empty workspace: sign in to the school once
(import an existing OTP seed in the sign-in sheet), and copy the release data
folder into the development one by hand if you need its courses, deleting
`course-files-root.json` from the copy. Turn on Google Drive only with a test
Google account: the development app uses the same Drive app folder.

On macOS both `yarn desktop:dev` and the standalone development bundle from
`yarn desktop:build --debug --bundles app` sign with the same Apple Development
identity (a Personal Team works), which keeps their Keychain access stable
across rebuilds. Both commands use the only valid Apple Development identity
automatically. With multiple identities, select one in your shell profile:

```sh
security find-identity -v -p codesigning   # pick an "Apple Development" SHA-1
export ISCT_MACOS_DEV_SIGNING_IDENTITY=<SHA-1>
```

If no Apple Development identity is installed, create one in Xcode under
Settings → Accounts, or use `yarn desktop:build --debug --no-bundle` to compile
without creating an app bundle.

Use the same target, debug flag and signing environment when packaging an
existing binary with `yarn tauri bundle`. For a debug build, also reuse the
`ISCT_DEV_VERSION` printed by the first build so the bundle version matches
the version compiled into the app. For a debug build with the release
identity, see [macOS signing](desktop-release.md#apple-developer-signing-and-notarization).

A debug binary started any other way (such as `cargo run`) would use the
release app's data and credentials, so it refuses to start.

## Repository map

```text
apps/desktop/
  src/                     React application and disposable view caches
    app/                   application composition, routes and lifecycle
    pages/                 desktop screens
    features/              feature UI and document viewers
    platform/              Tauri client, query hooks and platform presentation
    lib/                   desktop presentation helpers and preview fixtures
    generated/             contracts generated from Rust
  src-tauri/               Tauri host, native ports, commands and HTTP MCP
  tests/                   every frontend test: harness, unit, e2e and live
  public/                  desktop web assets
crates/app-core/           Core facade, commands, queries and wiring
crates/app-jobs/           plan engine and background jobs
crates/app-local/          SQLite, ingest and local files
crates/app-school/         school sessions, requests, page parsers and embedded pages
crates/app-infra/          shared I/O and runtime infrastructure
crates/app-rules/          pure domain rules and read models
crates/tool-matrix/        Matrix scan, optional OCR engine, model and replay tools
crates/app-ffi/            native Core facade and generated contract bridge
apps/ios/                  SwiftUI app over the native SDK
apps/android/              Compose app over the native SDK
bindings/                  Swift package and Kotlin/AAR packaging
resources/locales/         shared UI translation resources
resources/design/          original icon artwork
design/                    design tokens generated for every shell
config/                    cross-platform build configuration (OAuth clients)
scripts/                   desktop, bindings, checks, data and shared build tools
docs/                      runbooks, user pages, legal texts, LMS API and verification evidence
```

The SwiftUI and Compose applications live in `apps/ios/` and `apps/android/`.
Swift/Kotlin SDK packages live under `bindings/`, backed by the shared Rust
facade in `crates/app-ffi/`.

Platform manifests and build configuration stay beside the owning app. The
root Yarn/Cargo workspaces retain one lockfile each and the Rust build output
remains at root `target/`. Root commands delegate to the desktop workspace.
Builds are not incremental: each way of building a crate (build, check, clippy,
a feature set, another worktree) keeps its own incremental folder, over 10 GB in
a day of checks. `CARGO_INCREMENTAL=1` turns it on for a stretch of edits to one
crate; `yarn rust:prune --days 0` deletes what it left.
`yarn backend:test` runs every Rust test with one shared feature set, so each
crate is compiled for testing once; CI tests the sets the apps ship with.
Generate desktop TypeScript contracts with `yarn core:types`; the exporter
belongs to Core and does not require compiling Tauri. Tests that need
Isct-Data read it from `ISCT_DATA_DIR` (`apps/desktop/tests/README.md`).

A ready `release/X.Y.Z` PR to `main` builds the desktop and mobile packages
alongside the full test suite. `Platform checks` requires both. The merge queue
checks the packages against the queued tree. Publication reuses that PR run's
artifacts for [new versions and refreshes](desktop-release.md).

## Desktop Core checkpoint

Desktop consolidation through Phase 5 is complete. The frontend renders Core
read models, caches per-view query answers (TanStack Query) and forwards typed
intents; Rust owns validation,
revisions and domain state. Academic date calculations use JST, and stored
plan timestamps use explicit offsets. The signed macOS checkpoint and its
verification coverage are recorded in
[Core consolidation checkpoints](verification/core-consolidation.md).

The Core contracts (transport mapping, records, services, ports, read models,
mutations, errors and shutdown) are decisions in slotledger; `npx slotledger status`
lists them. See the [documentation index](README.md). The desktop MCP adapter
shares those services at `http://127.0.0.1:47832/mcp` while the app is open; authentication
is configured in Settings → AI agent access.

The native SDK is implemented in `crates/app-ffi`, with generated Swift/Kotlin
packages under `bindings/`. See [native SDK integration](core-ffi.md) for
service operations, cancellation, native ports, build commands and verification
boundaries.

Debug builds display the base version plus a UTC build timestamp and Git revision.
`dirty` records uncommitted working-tree changes at build time, including documents.
The displayed version stays fixed after the build is committed.

## Data and security boundaries

- SQLite is the authoritative workspace store. The frontend does not persist a
  second writable workspace.
- School-owned data is refreshed from allowlisted official pages. Failed or
  partial imports keep the last valid rows.
- School credentials, OTP material, OAuth tokens and the optional cloud
  encryption password live in the operating-system credential vault and are
  never returned to the WebView.
- Google Drive stores the readable workspace export as
  `IsctCompanion.json` in the provider's private app folder.
- Optional school-credential sync uses a separate AES-256-GCM encrypted file.
  Its encryption password (12–128 characters for a new one) stays on the local
  device and must be entered separately on another device.
- Site customization runs only inside allowlisted school WebViews and has no
  bridge to workspace data or native secrets.

Cloud provider registration is documented in
[docs/cloud-provider-setup.md](cloud-provider-setup.md). Persistence
boundaries are documented in [docs/data-ownership.md](data-ownership.md);
school import rules are slotledger decisions (`approach/school-provider-boundary`,
`d/sgfx8a`).

## Scope

The app reads school data and helps organize local plans. It may fill an
assignment's LMS draft area, which the user saves; it never submits
assignments, changes enrollment, publishes official calendar data or provides a
server-side polling service. Distribution signing, notarization and public
hosting remain release configuration.

Rust CI uses two caches through the shared `rust-caches` action:
`Swatinem/rust-cache` retains external dependencies, and jobs that opt in also
use sccache for workspace libraries. The latter keys compiled output by content, so checkout timestamps do not force
unchanged OCR algorithms through code generation.
`tool-matrix` owns Matrix scan sessions, the vision port and its optional recognition engine.
Core business code and unrelated Core feature changes therefore do not invalidate
that engine.
Compiler, target, profile, engine source/model and shared dependency changes
still select different compiled output. Final linking and build scripts still
run. Cargo may print `Compiling tool-matrix` on a hit; the action's post-job sccache
statistics show whether the compiler output was reused. `cargo clippy` replaces
`RUSTC_WORKSPACE_WRAPPER` with clippy-driver, so lint steps do not use the
compiler cache; the reuse is in `cargo test` and `cargo check` steps.

Main publishes the shared Rust and Gradle caches. On each main push, Warm
caches selects quick jobs for changed build inputs and checks the iOS SDK
dependency cache using the release job's runner and key. An exact match skips
the archive download and SDK build. The workflow also runs the full release
checks weekly. To prewarm a single release cache on main, run
**Ops / Warm Caches & Weekly Audit** with `ios-sdk`, `rust-contracts`, or `android-sdk`. The selected job builds the SDK or
compiles the Rust test targets without running simulators or Rust tests.
The Android job compiles Kotlin to populate Gradle's dependencies. The quick
and full suites keep separate keys on desktop and on Android, so every push to
main can save what the quick ones use. Release packaging uses neither Rust cache.

`rust-cache` drops files older than a week from an archive that does not match
exactly. Before main saves one, the action's `stamp` step gives all build output
the same new time, so an archive is never restored with only part of its
libraries. Old versions of a dependency stay in the archives until the Rust
version changes, which starts new ones.

The iOS SDK job summary reports cache setup time, exact dependency cache
matches, and the time and third-party Cargo artifact reuse for each build
phase.

Platform checks' route job (`scripts/checks/route-platform-checks.sh`) prints
one `<job>=true|false` line per job for the changed paths and suite mode.
Draft pull requests run only the fast Linux checks (`frontend`, `rust` and
`core-contracts`) and defer macOS, Windows, iOS and Android jobs until the PR
is marked ready for review. `merge_group` (GitHub Merge Queue) runs every routed
check again, except that it leaves out the macOS and iOS jobs when the PR holds
the latest `main`, the queued source is the same as the PR's, and the PR's own
checks passed on it while it was ready. A PR behind `main` runs them all, so
update its branch before queueing it. A branch without a pull request runs none;
when it needs a cross-platform check, start one with
`gh workflow run platform-checks.yml --ref <branch>`, which runs every quick
job. A pull request whose
base is neither `main` nor `release/*` runs the same checks under the name
`Platform checks (branch)`, which does not satisfy `main`'s required check:
push again after retargeting it.
When a run starts and ends, `.github/workflows/pr-check-board.yml` updates one
comment on the pull request with each job's result. It runs from `main`, so a
change to it takes effect only after merging.
Every ready change to Core type-checks the iOS app against Core's bindings
(`yarn sdk:check-ios`, the same on a Mac) and runs Core's tests with the desktop's features and the command line.
