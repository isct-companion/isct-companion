/**
 * The version a development or debug build carries: the package version
 * marked `dev`, with nothing that changes from one build to the next.
 * `crates/app-core/build.rs` and Tauri's build script rerun whenever it
 * changes, so a per-build stamp would recompile Core on every launch even
 * when only the frontend or the shell changed.
 */
export function developmentVersion(version) {
  const base = version.split("+")[0];
  return `${base}${base.includes("-") ? "." : "-"}dev`;
}
