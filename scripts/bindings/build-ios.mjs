import { join } from "node:path";
import {
  mkdirSync,
  copyFileSync,
  rmSync,
  writeFileSync,
  readFileSync,
} from "node:fs";
import {
  run,
  generate,
  sdkFeatureArgs,
  iosDeploymentTarget,
  target,
  root,
  output,
  generated,
} from "./common.mjs";
import { reportCargo, reportStep } from "./ios-build-report.mjs";
import { identityEnv } from "../lib/oauth-config.mjs";
if (process.platform !== "darwin")
  throw new Error("Building XCFrameworks requires Xcode");
const profile = process.env.ISCT_SDK_PROFILE ?? "release";
const ocr = !process.argv.includes("--no-ocr");
// `--demo`: the screenshot scene for the iOS demo app, which only a debug
// build carries (app-core refuses it in release). The Swift API is the same
// either way; the app's build phase checks the scene and the demo identifier
// come together (apps/ios/project.yml).
const demo = process.argv.includes("--demo");
if (demo && profile !== "dev")
  throw new Error("--demo builds only with ISCT_SDK_PROFILE=dev");
// The bindings are generated from the same features the library has, so the
// campus map's records and calls are in the Swift package.
const sdk = { ocr, campusMap: true, volatileWebSessions: true };
const bindingFeatures = sdkFeatureArgs({ ...sdk, bindgen: true });
const targetFeatures = sdkFeatureArgs({ ...sdk, demo });
reportCargo("Host Rust and bindgen", [
  "build",
  "-p",
  "app-ffi",
  ...bindingFeatures,
  "--locked",
  "-j",
  "2",
]);
reportStep("Generate bindings", generate);
const headers = join(output, "headers");
mkdirSync(headers, { recursive: true });
copyFileSync(join(generated, "IsctCoreFFI.h"), join(headers, "IsctCoreFFI.h"));
copyFileSync(
  join(generated, "IsctCoreFFI.modulemap"),
  join(headers, "module.modulemap"),
);
const options = [];
// The simulator runs the host's architecture, so an Intel Mac needs the
// x86_64 slice. `--simulator-only` / `--device-only` build one slice for a
// faster local loop.
const simulator =
  process.arch === "x64" ? "x86_64-apple-ios" : "aarch64-apple-ios-sim";
const triples = process.argv.includes("--simulator-only")
  ? [simulator]
  : process.argv.includes("--device-only")
    ? ["aarch64-apple-ios"]
    : ["aarch64-apple-ios", simulator];
for (const triple of triples) {
  reportCargo(
    triple,
    [
      "build",
      "-p",
      "app-ffi",
      "--target",
      triple,
      "--profile",
      profile,
      ...targetFeatures,
      "--locked",
      "-j",
      "2",
    ],
    {
      env: {
        ...process.env,
        ...identityEnv(),
        CARGO_TARGET_DIR: target,
        IPHONEOS_DEPLOYMENT_TARGET: iosDeploymentTarget,
      },
    },
  );
  options.push(
    "-library",
    join(
      target,
      triple,
      profile === "dev" ? "debug" : profile,
      "libapp_ffi.a",
    ),
    "-headers",
    headers,
  );
}
const artifacts = join(root, "bindings/swift/artifacts");
mkdirSync(artifacts, { recursive: true });
const framework = join(artifacts, "IsctCore.xcframework");
// The marker says which scene the library holds (the Xcode build checks it):
// gone until the new library is in place, so a build stopped halfway leaves
// none rather than a stale one.
rmSync(join(artifacts, "sdk-build.json"), { force: true });
rmSync(framework, { recursive: true, force: true });
reportStep("Assemble XCFramework", () =>
  run("xcodebuild", ["-create-xcframework", ...options, "-output", framework]),
);
copyFileSync(
  join(generated, "IsctCore.swift"),
  join(root, "bindings/swift/Sources/IsctCore/Generated.swift"),
);
writeFileSync(
  join(artifacts, "sdk-build.json"),
  JSON.stringify(
    {
      version: JSON.parse(readFileSync(join(root, "package.json"), "utf8"))
        .version,
      profile,
      ocr,
      demo,
      minimumIos: iosDeploymentTarget,
    },
    null,
    2,
  ),
);
