# Swift Core SDK

Run `yarn sdk:ios` at the repository root. It generates `Sources/IsctCore/Generated.swift`
and `artifacts/IsctCore.xcframework`. Add this folder as a local Swift package and
`import IsctCore`. The wrapper target uses Swift 5 language mode; clients may use Swift 6.
The binary package supports iOS 17 and newer. The host smoke compiles the generated
source directly against a host dynamic library; it is not a macOS SDK artifact.

Implement `NativeVault` and the platform capabilities your shell supports, open
one `Session`, subscribe before the first snapshot, and forward lifecycle facts.
Await a service method through `session.answer { try await $0.… }`. At final
teardown await `session.shutdown()` before releasing it. Widgets read the app's
published glance snapshot; they do not instantiate Core or load OCR.

Cancelling a Swift task that waits in `answer` (or in an operation's `value()`)
throws Swift's `CancellationError` and ends that wait. Core continues work it already admitted, including a
database or file commit. A Core-requested cooperative cancellation remains an
`SdkError` with the code `.cancelled` when the Swift task itself was not cancelled.

See [the integration contract](../../docs/core-ffi.md) and the actual Swift client
in `crates/app-ffi/tests/foreign/Smoke.swift`. The Native Core SDK CI artifact
contains the generated sources, binary XCFramework and this package manifest.
