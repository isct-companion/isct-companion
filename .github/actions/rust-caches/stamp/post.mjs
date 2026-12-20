// rust-cache deletes files older than a week from an archive whose key does
// not match exactly, and restoring keeps each file's time. The libraries built
// first reach that age first, and everything above them is then compiled again
// in every job until main happens to save a new archive. One new time for all
// files keeps an archive whole, and Cargo still finds it fresh, as no
// dependency is newer than what was built from it.
import { existsSync } from "node:fs";
import { readdir, utimes } from "node:fs/promises";
import { join } from "node:path";

const target = join(process.env.GITHUB_WORKSPACE, "target");
// Only main saves an archive.
if (process.env.GITHUB_REF === "refs/heads/main" && existsSync(target)) {
  const now = new Date();
  const entries = await readdir(target, {
    recursive: true,
    withFileTypes: true,
  });
  const paths = entries
    .filter((entry) => entry.isFile() || entry.isDirectory())
    .map((entry) => join(entry.parentPath, entry.name));
  for (let at = 0; at < paths.length; at += 200)
    await Promise.all(
      paths.slice(at, at + 200).map((path) => utimes(path, now, now)),
    );
  console.log(`Stamped ${paths.length} files and folders.`);
}
