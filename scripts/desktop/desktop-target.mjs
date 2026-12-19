import { execFileSync } from "node:child_process";

export function hostTriple() {
  const info = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  return /^host: (.+)$/m.exec(info)?.[1];
}

/** The target asked for, which Cargo then builds in a folder of its own. */
export function requestedTarget(flags) {
  const targetIndex = flags.indexOf("--target");
  return (
    flags.find((flag) => flag.startsWith("--target="))?.slice(9) ??
    (targetIndex < 0 ? undefined : flags[targetIndex + 1]) ??
    process.env.CARGO_BUILD_TARGET
  );
}

export function desktopTarget(flags) {
  return requestedTarget(flags) ?? hostTriple();
}

/** The desktop OS a target triple builds for; no other system is a product target. */
export function targetOs(target) {
  if (target.endsWith("-apple-darwin")) return "macos";
  if (target.endsWith("-pc-windows-msvc")) return "windows";
  throw new Error(
    `IsctCompanion builds only for macOS and Windows, not ${target}.`,
  );
}
