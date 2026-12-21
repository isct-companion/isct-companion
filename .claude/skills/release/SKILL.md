---
name: release
description: Release a new IsctCompanion version by merging a verified release/X.Y.Z PR into main for automatic tagging and publication. Use when the user asks to release, cut, tag or mark a version ("发布 1.1.8", "标记为 1.1.8", "release a patch").
---

# Release a desktop version

Merge a verified `release/X.Y.Z` to `main` to publish a new IsctCompanion
version. GitHub tags the squash commit and starts the desktop and mobile
release workflows after it verifies the candidate.

## 1. Start from an up-to-date main

```bash
git fetch origin
git status --short
```

Work in the main checkout on `main`, level with `origin/main` (neither ahead
nor behind), then `git switch -c release/<version>`. Files the user has changed
but not committed are theirs: leave them alone and stage only by path in step 5.

## 2. Bump

For an explicitly requested refresh of the current published stable version,
keep its version, include the requested fix or release note changes and
continue at step 4. Stage only those changes in step 5 and name the refresh
in the PR. See [the refresh procedure](../../../docs/desktop-release.md#refresh-the-current-stable-version).

The user names the version. Ask if they did not. A fix release is a patch
(`1.1.7` → `1.1.8`).

```bash
yarn release:bump <version>
```

`scripts/release/bump.mjs` rewrites every place the release validates (both
`package.json`s, `tauri.conf.json` version and macOS `bundleVersion`,
`Cargo.toml`, `Cargo.lock`), reads them back, and refuses a version that is not
newer than the files and the latest `v*` tag, or files that already disagree.
It prints the commits since the last tag. Never edit those six places by hand.
`yarn release:bump --check` lists them.

## 3. Write the release notes

Create `docs/releases/<version>.md`; the release workflow requires it. Read the
two previous files first and match them:

- one `- ` bullet per change a user would notice, in English;
- the most serious fix first;
- say what changed for the user, not how: no commit hashes, file names or
  internal type names;
- skip changes nobody can see (tests, refactors, tooling).

Build them from the commits the bump printed, reading a commit's body when its
subject is not enough. Show the user the notes before committing.

## 4. Validate the version and notes locally

```bash
GITHUB_REF=refs/tags/v<version> node scripts/desktop/desktop-release.mjs validate
```

If `docs/verification/manual-checks.yaml` changed since the last tag, run
`node scripts/checks/manual-acceptance.mjs render` and include the regenerated
`docs/verification/manual-acceptance.md`. The full suite runs on the ready PR.

## 5. Commit

```bash
git add Cargo.lock package.json apps/desktop/package.json \
  apps/desktop/src-tauri/Cargo.toml apps/desktop/src-tauri/tauri.conf.json \
  docs/releases/<version>.md   # plus any fix the gate needed
git commit -m "Release IsctCompanion <version>"
```

The commit carries the user's name only: no `Co-Authored-By` or other AI
attribution line.

## 6. Verify the release branch and merge

```bash
git push -u origin release/<version>
```

With the user's approval, open a PR to `main` using the repository template.
Mark the PR ready when the candidate is complete. **CI / PR & Merge Checks**
automatically runs the full suite and builds and signs every platform.
Keep the run ID for retries. If CI reports a different merge tree, update
the branch from `main` and push again.

Wait for `Platform checks`. Check the squash message and all human authors
before queueing the PR. The queue verifies the existing packages.

## 7. Watch automatic tagging and publishing

Check **Release / Tag & Promote** first, then the three platform release workflows
it starts on `v<version>`. Report the run links and any failed check. The tag uploads the
verified candidate packages. Retry failed uploads with the same candidate run ID.
Use the documented stable refresh in `docs/desktop-release.md` only when the user
requests a same-version refresh. Otherwise ship source fixes in the next patch.
