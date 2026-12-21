import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import path from "node:path";
import { nativeOAuthEnv } from "../lib/oauth-config.mjs";
import { requestedTarget } from "./desktop-target.mjs";

const PROFILE = "embedded.provisionprofile";

/**
 * Builds the `isctcomp` that signs in with the app's school accounts and
 * stages it as `Contents/Helpers/isctcomp.app`. Only for an app signed with
 * the release identity: `macOS` is that app's signing configuration, returned
 * with the command line among its files.
 *
 * It is a bundle of its own because macOS kills a program that claims the
 * app's keychain group without a provisioning profile beside it, which the
 * app's own profile is not for a second executable in Contents/MacOS. It is
 * signed under the app's identifier because the app's login-keychain items
 * open without asking only to that identifier.
 */
export function withMacCli(root, flags, macOS, { version, host, debug }) {
  const desktop = path.join(root, "apps/desktop/src-tauri");
  const { minimumSystemVersion } = JSON.parse(
    readFileSync(path.join(desktop, "tauri.conf.json"), "utf8"),
  ).bundle.macOS;
  const target = requestedTarget(flags);
  execFileSync(
    "cargo",
    [
      "build",
      "--locked",
      ...(debug ? [] : ["--release"]),
      ...(target ? ["--target", target] : []),
      ...["-p", "app-core", "--features", "cli-app-login", "--bin", "isctcomp"],
    ],
    {
      cwd: root,
      stdio: "inherit",
      env: {
        ...process.env,
        ...nativeOAuthEnv(),
        ISCT_APP_VERSION: version,
        // As Tauri sets it for the app, so both builds share dependencies.
        MACOSX_DEPLOYMENT_TARGET: minimumSystemVersion,
      },
    },
  );
  const output = path.join(
    path.resolve(root, process.env.CARGO_TARGET_DIR ?? "target"),
    target ?? "",
    debug ? "debug" : "release",
  );
  const built = path.join(output, "isctcomp");

  const bundle = path.join(output, "cli-mac/isctcomp.app");
  const contents = path.join(bundle, "Contents");
  const info = path.join(contents, "Info.plist");
  rmSync(bundle, { recursive: true, force: true });
  mkdirSync(path.join(contents, "MacOS"), { recursive: true });
  copyFileSync(built, path.join(contents, "MacOS/isctcomp"));
  copyFileSync(macOS.files[PROFILE], path.join(contents, PROFILE));
  copyFileSync(path.join(desktop, "isctcomp/Info.plist"), info);
  for (const [key, value] of [
    ["CFBundleShortVersionString", version],
    ["CFBundleVersion", version],
    ["LSMinimumSystemVersion", minimumSystemVersion],
  ])
    execFileSync("plutil", ["-insert", key, "-string", value, info]);
  execFileSync(
    "codesign",
    [
      "--force",
      ...["--sign", macOS.signingIdentity],
      ...["--identifier", host],
      ...["--entitlements", path.join(desktop, "isctcomp/Entitlements.plist")],
      ...["--options", "runtime"],
      ...(debug ? [] : ["--timestamp"]),
      bundle,
    ],
    { stdio: "inherit" },
  );
  return {
    ...macOS,
    files: { ...macOS.files, "Helpers/isctcomp.app": bundle },
  };
}
