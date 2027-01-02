# Native Core SDK

`crates/app-ffi` exposes the `Core` facade from `app-core` to Swift and Kotlin
using pinned UniFFI 0.32.2. The facade coordinates the rules, local store,
school gateway and background jobs. The adapters share one domain contract
(recorded in slotledger) and use the naming conventions of each generated
language. Core's crates have no UniFFI, Tauri or mobile-framework dependency.

## Build and integration

| Command               | Output                                                                                                              |
| --------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `yarn sdk:generate`   | Swift/Kotlin sources under ignored `target/native-sdk/generated/`                                                   |
| `yarn sdk:test`       | Real Core calls from Swift 6 and Kotlin/JVM                                                                         |
| `yarn sdk:test --ocr` | Same clients with optional scanner preparation/inference                                                            |
| `yarn sdk:ios`        | Device + Apple Silicon simulator XCFramework and a local Swift package in `bindings/swift/`                         |
| `yarn sdk:check-ios`  | Nothing to ship: type-checks the iOS app and its extensions against this checkout's Core                            |
| `yarn sdk:android`    | Android arm64 AAR (`--with-emulator` adds x86_64), dependency POM and generated Kotlin source in `bindings/kotlin/` |

Builders default to release; `ISCT_SDK_PROFILE=dev` selects a faster debug SDK
and is recorded in `artifacts/sdk-build.json`. Generated sources and binaries
are ignored. Swift/Kotlin packages must be regenerated together with the Rust
library: UniFFI checks signatures at load time. The native-sdk workflow runs
both device builds and simulator clients, and uploads the complete SDK folders
as explicitly named `dev-ci` acceptance artifacts. These debug artifacts are not
an app-store or Maven release; release packaging is a separate workflow concern.
The workflow intentionally runs for matching pull requests and again when a
matching SDK/Core path lands on `main`. The latter packages and exercises the
exact merged revision; path filters keep unrelated main-branch changes out.

The Swift package supports iOS 17 and newer. It does not declare macOS support:
the host smoke links generated source directly to a host dynamic library and is
only a binding-contract check. Swift requires Xcode and installed iOS
device/simulator SDKs. The simulator smoke additionally requires an installed
runtime, supplied by CI. Android needs
`ANDROID_HOME`, `NDK_HOME`, Android API 34/build tools 36, Java and a Kotlin
compiler. `scripts/bindings/android-smoke.mjs` loads the AAR's Kotlin and native
library on Android ART using a running emulator. It does not use a school account.

Android API 34 is the current product `minSdk`, independently of the API 34 CI
emulator used for packaged acceptance. The build scripts keep the native Clang
target, AAR manifest and D8 output on that single floor. Android's
[NDK build documentation](https://developer.android.com/ndk/guides/other_build_systems)
defines the API suffix on a Clang target triple as `minSdkVersion`, while the
[D8 documentation](https://developer.android.com/tools/d8) defines `--min-api`
as the output DEX compatibility floor. A lower product floor needs a complete
AAR test on that API, including JNA and the arm64 OCR runtime; the API 34 value is
therefore retained pending that decision.

The Swift wrapper target uses Swift 5 language mode because this pinned UniFFI
version's async foreign-callback template fails Swift 6 region-isolation
checking. The public records are Sendable and the consumer smoke compiles in
Swift 6. This confines the compatibility setting to the generated SDK module;
SwiftUI applications can use Swift 6. Generated Kotlin may emit harmless
UNUSED_EXPRESSION warnings on newer compilers; sources are not patched.

## One session and explicit operation ownership

Create `Session.open(config, vault, browser?, webCookies?, platform)` once per app
data directory. `platform` is the shell's own case of `PlatformPorts`: the iCloud
store and web authentication of iOS, or the browser and account tokens of Android.
Both cases are in the type on every target, because the bindings are generated from
the host's library (a release library for a phone is stripped of the metadata), and
each target compiles only what its own case needs. Opening storage runs on an owned worker. Directory
paths must be absolute and supplied by the native shell. The SDK keeps one
`store/<generation>/store.db` in that directory and copies the user tables of an
earlier `user.db` found there once (`crates/app-local/src/store/root.rs`); it does
not migrate an installed desktop app's container. The vault implements Core account names and must preserve the app's
Keychain/Keystore identity. Credentials never appear in query results.

A method that reads, writes or waits for something is asynchronous and answers
its own type: `commit` a `WorkspaceCommit`, `scheduleQuery` a
`ScheduleSnapshot`. Core owns the work from the moment the call reaches it, so
the work outlives the wait. What a shell only tells Core (`suspend`, `resume`,
`syncHint`, the school page's Back, Forward and Reload) is synchronous, reaches
Core in call order and answers nothing. The planner sees a network hint before
a subsequent deadline callback. `wakeDirective` returns the last published plan,
and the next evaluation can still publish a newer revision. WebView navigation
and the cloud pass on resume run separately from this dispatch. `commit`
takes one intent and answers the changes it made and the commit `seq`; a save of
a row the shell showed carries that row's `rev`, which Core checks;
`scheduleQuery` results carry the `seq` they were read at.

- A Swift/Kotlin task that stops waiting does not abort admitted work.
- A cancelled Kotlin coroutine stops waiting by itself. UniFFI's Swift methods
  do not hear a cancellation, so Swift calls go through
  `session.answer { try await $0.commit(intent: intent) }`, which throws
  `CancellationError` at once; an `SdkError` coded `cancelled` is Core's own
  answer, such as a closed prompt.
- Work with an identity is an `Operation`: the photo scan, whose progress events
  name it, a background opportunity, which the shell cancels, and a campus print,
  which the print screen finds again. `status()` tells how it stands and
  `awaitResult()` (`value()`, which detaches when its task is cancelled) how it
  ended, as a case of `OperationResult`: UniFFI objects take no type parameter.
  `detach()` ends this handle's waits, and the work goes on. `cancel()` asks the
  work to stop, and returns false for a print, which always finishes.
- `shutdown()` closes admission and waits for owned work and native browser
  shutdown. A 15-second wait expiry returns typed Timeout while the drain keeps
  running; call shutdown again to wait. Repeated successful shutdown is safe.
- A native browser shutdown failure remains a typed error on subsequent waits.
- Finalization initiates cleanup off the foreign thread. Applications should
  explicitly await shutdown; a destructor cannot guarantee cleanup at process exit.

## Services

| Surface               | Main methods                                                                                                                                                                            |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Workspace/read models | `commit`, `scheduleQuery` (view queries, including `records(fields)`), `finderQuery`                                                                                                    |
| Accounts              | `credentialStatus`, `connectSchool`, `schoolOtpCode`, `readSavedSecret`, `deleteCredentials`                                                                                            |
| School                | `openSchool`, `schoolWebPage`, `schoolSession`, `schoolLifecycle`, `leaveSchool`, back/forward/reload                                                                                   |
| Reads                 | `syncHint` (the planner decides what is read), `syncSnapshot`                                                                                                                           |
| Files/notes           | `openMaterial`, `loadPicture` for a picture in LMS text, which `lmsBlocks` cuts out of the text                                                                                         |
| Hand-in               | `prepareHandIn`, `cancelHandIn` for the current mobile file selection and its LMS draft request                                                                                         |
| Backup/cloud          | `exportBackup`, `importBackup`, `cloudState`, `syncCloud`, `setCloudEnabled`, `setCloudAutomatic`, `restoreCloud`                                                                       |
| Lifecycle             | `suspend`, `resume`, `wakeDirective`, `deadlineReached`, `beginBackgroundOpportunity`, `endBackgroundOpportunity`, `shutdown`, `checkAndroidUpdate`                                     |
| Optional OCR          | `capabilities`, `prepareScanner`, `scanMatrix`                                                                                                                                          |
| Campus printer        | `campusPrinterState`, `campusPrinterCapabilities`, `campusPrintIsPdf`, `campusPrintImageLayout`, `campusPrintSelection`, `campusPrint`, `campusPrintProgress`, `acknowledgeCampusPrint` |

Both phones submit a native document reader to `campusPrint`. The session
retains the operation from file preparation through delivery. Opening a print
screen reads `campusPrintProgress`; dismissing the result acknowledges its ID.
The result lives for the current process.

Core decides due work and when it is next due. The shell supplies
network/foreground/browser facts and keeps one timer from Core's
`WakeDirective` (the `wakeDirective` event, or `wakeDirective` after a missed
one): when it fires it calls `deadlineReached` with the directive's revision.
There is no periodic wake. Out of front the shell asks its OS for background
opportunities at the directive's `background` times, network and local work
apart, and runs each through `beginBackgroundOpportunity` (cancel it or call
`endBackgroundOpportunity` when the OS takes the time back). Give concurrent
opportunities distinct IDs. The budget starts at the call, and expiration also
applies while the worker is waiting to start. The OS decides whether and how
late an opportunity comes.

## Contract generation and errors

The build script reads Core's serde records/enums and mechanically generates
UniFFI value types. No independent Swift/Kotlin list of intent/query cases is
maintained. The dynamic `serde_json::Value` fields are represented by `JsonValue`
(valid JSON text); service methods and intent/query/result discriminants remain
typed. Arrays become foreign lists and Core's deserializer rechecks fixed lengths.
Business validation, timestamps, revision checking and commits remain in Core.
Foreign callers supply complete records, including default field values; Core's
custom serde defaults are not automatically foreign constructor defaults.
`openSchool(site, surface, entry)` dispatches in UI call order and returns
`SchoolWebResult` immediately. Navigation and sign-in complete through the existing events.

`schoolWebPage` answers the page Core's `schoolWebPage` event carries; read it after subscribing and keep the
higher `revision`.

Every failure is one shape, `CoreFailure`: a stable `code`, the `params` its copy
interpolates, and `detail`, diagnostic text for the log. `SdkError` (Kotlin's
`SdkException`) carries it in both directions. React to `code`, show the copy
`error.<code>` (`errorCopyKey`) with the params, and never show or parse `detail`.
The code list lives in `app_rules::error` and generates the foreign
`ErrorCode` enum. Each crate maps its errors to codes and parameters through
`Coded` beside the error types it owns. Add copy for a new code in the three
catalogs.

Core logs a failure once, as it crosses the boundary; a shell does not log it
again. A cancelled call or a closing session is not logged. A failure a shell
raises into Core keeps its code: the cloud stores' and Drive's reach the sync
state as they are (`ProviderState.failure`), `conflict` makes the sync merge and
write again, and `cancelled` means the person closed the prompt.

After `internal`, query again before deciding whether to retry; the SDK never
automatically replays a mutation. Invalid foreign input is `invalid-input`; an
impossible Core-to-SDK projection is `internal`.

## Subscriptions and native callbacks

Call `subscribe()` before the first queries, then consume queued
`next()` updates. Each carries one `CoreEvent`, a case for every event of
`app_core::events::CoreEvent` with its value in the types the methods answer,
and a per-session sequence. Every commit that changes a row emits
`workspaceChanged` with its source (`userIntent` for mutations) and the
`changes` it made, published by Core's commit path after the commit in every
shell; background changes are coalesced to at most one event per source per
250 ms. Query answers name the `reads` they depend on; re-run the queries whose
`reads` meet the event's `changes`. The mobile shells check what they show after
every such event, one whose `changes` are only `freshness` included. Delivery failure does not turn that committed mutation into an operation
failure. `importBackup` imports through the cloud journal like the desktop
(written as this device's newest edits, then uploaded), so it and a cloud
version restore both emit `cloudRestore`. Pass the original text to
`importBackup`. Malformed JSON and invalid backup documents both return
`cloud-format` before any changes are made.
Query results are authoritative. The `schoolSession` event carries the same
complete, revisioned snapshot as the method `schoolSession`.

The bounded queue holds 128 events. A slow consumer receives `SnapshotRequired`
and must re-run its queries, including `schoolSession` and `syncSnapshot`. `unsubscribe()` wakes pending next calls and
returns Closed; it does not free the Kotlin object handle, which also has the
generated `close()` resource method. Session shutdown closes subscriptions.

Native ports are mechanisms:

- `NativeVault`: blocking Keychain/Keystore operations, called on workers.
- `NativeBrowser`: promptly enqueue UI work. Report every request fact and
  carry out Core's decisions as [core-school-browser.md](core-school-browser.md)
  describes; inject nothing into school pages. `BrowserEvents` reports
  completion using browser generation, page sequence and action ID, and
  `historyChanged` reports whether each view and popup can go back or
  forward; Core decides what the app's Back and Forward do. Never
  synchronously wait for the main thread from a callback. Shutdown disables
  native admission.
- `NativeDownloadSession`: the school WebView cookie store for Core HTTP:
  `cookieHeader` reads it (empty means signed out), `storeSetCookies` writes
  server cookies back (iOS `WKHTTPCookieStore`, Android `CookieManager` + flush).
- `NativeCloud`: async provider transport; Core owns merge/queue/recovery policy.
- `NativeReminderPort`, installed by `attachReminderPort`: report the system's
  pending reminder times and payloads, then apply Core's registrations, updates,
  cancellations and immediate deliveries. Core records possible OS ownership
  before dispatch and uses the port's receipt to distinguish confirmed results.
- `NativeOwnerCheck`, installed by `attachOwnerCheck`: the system's prompt that
  the device's owner is there (biometrics, or the device passcode).
  `readSavedSecret` answers only after it says `Confirmed`; without the port
  every saved secret stays closed. Decide nothing else here: which secrets
  need the check, and that one answer counts for five minutes, is Core's. Ask
  the system each time Core calls.

`BrowserEvents` holds only a weak engine listener. Stale generations are rejected
by Core, and callbacks retained beyond shutdown return Closed. Native browser
presentation, OAuth UI and authorization prompts are implemented when each shell
lands; no Tauri adapter is imported into the SDK.

## OCR

`ocr` is an optional Cargo feature; a base SDK works without model/runtime code.
The SDK uses `tool-matrix` for scans and initializes the scanner lazily.
`prepareScanner()` loads the model and warms up inference, which allows
device-side verification without private images. Model failure affects only
this capability. Scan progress arrives as
`ocrProgress` with the operation ID; the shell converts HEIC to a supported image format before calling.

The letter model runs on LiteRT on Android arm64: `tool-matrix` opens the
`libLiteRt.so` the app packages from `com.google.ai.edge.litert:litert`
(no Google Play services), so an SDK consumer that wants OCR declares that
dependency too; without it `prepareScanner()` reports a model error. iOS
device and simulator (arm64 and x86_64) run the model embedded by
`tool-matrix` using the system's CoreML framework.
Android x86_64 builds the unavailable backend, including
when the SDK's OCR feature is selected. Consumers use `capabilities().ocr` rather than
checking operating-system strings. Android emulator tests cover this fallback;
iOS simulator tests exercise model preparation and inference.

## Verification boundary

The real-facade Rust tests cover typed conversion, committed
writes after caller detachment, queue overflow/recovery, subscription disposal,
cooperative cancellation, timeout without aborting a commit, callback failures,
shutdown failures, stale callback rejection and native-port release.

The foreign smoke clients use a temporary real SQLite store and fake platform
ports. They exercise writes, conflicts, read models, parser/backup access,
subscriptions, optional OCR, suspension/resume and repeated shutdown. Device-side
CI uses the packaged native targets. Both clients cancel a task that waits for a
call, confirm that the wait ends, and verify that the admitted write still
completes. Real school sign-in, real cloud-provider
mutations and complete native UI flows remain native-shell acceptance work.

Commands and packaged-target CI evidence are recorded in the
[native SDK checkpoint](verification/native-sdk.md).
