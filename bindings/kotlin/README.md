# Kotlin / Android Core SDK

Run `yarn sdk:android` with `ANDROID_HOME` and `NDK_HOME` configured. The builder
produces `artifacts/app-core.aar` for arm64-v8a (add `--with-emulator` for an
x86_64 slice, used only to load the SDK on an x86_64 emulator), a dependency POM and
`artifacts/sdk-build.json`. Keep the generated library and Kotlin source in sync.
The current product compatibility floor is Android API 34 and is recorded in the
build metadata. API 34 is deliberately retained until the complete AAR, including
JNA and the arm64 OCR runtime, passes acceptance on a lower API level.

Consume the AAR as a local file and declare `net.java.dev.jna:jna:5.17.0@aar`
and `org.jetbrains.kotlinx:kotlinx-coroutines-android:1.10.2`, plus
`androidx.annotation:annotation-jvm:1.9.1` (and, for OCR,
`com.google.ai.edge.litert:litert:2.3.2`, whose native library Core opens), or publish the AAR
with its generated POM to a private Maven repository. Generated bindings and the
`Operation.value()` coroutine helper are compiled into `classes.jar`; do not also
compile the generated source in the consuming app. Keep the consumer R8 rules
(`consumer-rules.pro`, packed as the AAR's `proguard.txt`).

Create one `Session` with native ports. Subscribe before loading snapshots,
render Core read models and forward intents. At final teardown await
`session.shutdown()`, then call the generated object's `close()` to release its
native handle. `Subscription.unsubscribe()` stops event delivery; `close()` also
releases that object's handle. No domain state machine belongs in a ViewModel.

The x86_64 emulator slice reports OCR unavailable while the arm64 SDK enables it.
See [the integration contract](../../docs/core-ffi.md) and
`crates/app-ffi/tests/foreign/Smoke.kt` for a complete client.
