// Type-checks the iOS app and its extensions against the Swift bindings of the
// Core in this checkout, without building Core for iOS or linking anything:
// `yarn sdk:check-ios`. What only a build finds (resources, linking, signing)
// stays with `xcodebuild` in the release checks.
import { execFile } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  globSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { basename, join } from "node:path";
import { promisify } from "node:util";
import {
  capture,
  generate,
  generated,
  output,
  root,
  run,
  sdkFeatureArgs,
} from "./common.mjs";

if (process.platform !== "darwin")
  throw new Error("The iOS app's type check needs Xcode");
run("cargo", [
  "build",
  "-p",
  "app-ffi",
  ...sdkFeatureArgs({
    bindgen: true,
    campusMap: true,
    volatileWebSessions: true,
  }),
  "--locked",
]);
// The main branch fills the Rust cache with the build alone.
if (process.argv.includes("--build-only")) process.exit();
generate(["swift"]);

const spec = readFileSync(join(root, "apps/ios/project.yml"), "utf8");
const pow = spec.match(/^ {2}Pow:\n.*\n {4}exactVersion: (.+)$/m)?.[1];
const ios = spec.match(/^ {4}iOS: "(.+)"$/m)?.[1];
if (!pow || !ios) throw new Error("Pow or the iOS target left project.yml");
const powSources = join(output, `Pow-${pow}`);
if (!existsSync(powSources))
  run("git", [
    ...["-c", "advice.detachedHead=false"],
    ...["clone", "--quiet", "--depth", "1", "--branch", pow],
    ...["https://github.com/EmergeTools/Pow", powSources],
  ]);

const modules = join(output, "ios-check");
rmSync(modules, { recursive: true, force: true });
mkdirSync(join(modules, "ffi"), { recursive: true });
copyFileSync(
  join(generated, "IsctCoreFFI.h"),
  join(modules, "ffi/IsctCoreFFI.h"),
);
copyFileSync(
  join(generated, "IsctCoreFFI.modulemap"),
  join(modules, "ffi/module.modulemap"),
);
// SwiftPM writes this accessor for a package with resources.
const bundle = join(modules, "PowBundle.swift");
writeFileSync(
  bundle,
  "import Foundation\nextension Bundle { static var module: Bundle { .main } }\n",
);

const swift = (folder) =>
  globSync("**/*.swift", { cwd: join(root, folder) }).map((file) =>
    join(root, folder, file),
  );
const sdk = capture("xcrun", ["--sdk", "iphonesimulator", "--show-sdk-path"]);
async function swiftc(name, files, args) {
  const child = promisify(execFile)(
    "xcrun",
    [
      "swiftc",
      ...["-sdk", sdk, "-target", `arm64-apple-ios${ios}-simulator`],
      ...["-I", modules, "-I", join(modules, "ffi")],
      ...["-module-name", name, "-parse-as-library", "-suppress-warnings"],
      ...args,
      ...files,
    ],
    { maxBuffer: 64 << 20 },
  );
  try {
    await child;
    console.log(`${name}: ok`);
  } catch (error) {
    console.error(error.stderr || error.message);
    console.error(`${name}: failed`);
    process.exitCode = 1;
  }
}
const library = (name, files, version = "5") =>
  swiftc(name, files, [
    ...["-swift-version", version, "-emit-module", "-emit-module-path"],
    join(modules, `${name}.swiftmodule`),
  ]);
await Promise.all([
  library("IsctCore", [
    join(generated, "IsctCore.swift"),
    ...swift("bindings/swift/Sources/IsctCore").filter(
      (file) => basename(file) !== "Generated.swift",
    ),
  ]),
  library("IsctWidgets", swift("bindings/apple-widgets/Sources"), "6"),
  library("Pow", [...globSync(join(powSources, "Sources/**/*.swift")), bundle]),
]);
if (process.exitCode) process.exit();

// The targets of `apps/ios/project.yml`; a file missing here fails as an
// unknown name.
const app = "apps/ios/IsctCompanion";
const extension = (name, files, version = "5") =>
  swiftc(name, files, [
    ...["-swift-version", version, "-typecheck", "-application-extension"],
  ]);
await Promise.all([
  swiftc(
    "IsctCompanion",
    [...swift(app), join(root, "apps/apple-shared/NetworkPath.swift")],
    ["-swift-version", "5", "-typecheck"],
  ),
  extension("IsctWidgetsExtension", swift("apps/apple-widgets/Extension"), "6"),
  extension("IsctShare", [
    ...swift("apps/ios/IsctShare"),
    ...swift("apps/ios/ExtensionShared"),
    ...swift(`${app}/Shared`).filter(
      (file) =>
        !["QuickLookView", "ShareSheet", "SystemCamera"].includes(
          basename(file, ".swift"),
        ),
    ),
    join(root, app, "Design/Localization.swift"),
  ]),
  extension("IsctOpen", [
    ...swift("apps/ios/IsctOpen"),
    ...swift("apps/ios/ExtensionShared"),
    join(root, app, "Shared/SharedInbox.swift"),
  ]),
]);
