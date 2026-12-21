#!/usr/bin/env bash
set -euo pipefail

fail() { echo "$*" >&2; exit 1; }

release_version() {
  [[ $1 =~ ^release/([0-9]+\.[0-9]+\.[0-9]+)$ ]] ||
    fail "Expected a release/X.Y.Z branch, got $1."
  printf '%s\n' "${BASH_REMATCH[1]}"
}

commit_tree() {
  [[ $1 =~ ^[0-9a-f]{40}$ ]] || fail "Invalid commit SHA: $1"
  git rev-parse --verify "$1^{tree}" 2>/dev/null ||
    gh api "repos/$GH_REPO/git/commits/$1" --jq '.tree.sha'
}

verify_candidate() {
  local branch=$1 candidate=$2 release_sha=$3 candidate_tree release_tree
  release_version "$branch" >/dev/null
  candidate_tree=$(commit_tree "$candidate")
  release_tree=$(commit_tree "$release_sha")
  [[ -n "$candidate_tree" && "$candidate_tree" == "$release_tree" ]] ||
    fail "Merged source differs from the release candidate. Update the release branch from main and verify the resulting release content."
  # Restrict even an explicitly supplied run ID to the approved workflow,
  # release branch and exact candidate commit. Never accept a PR's artifacts.
  run_id=$(gh api "repos/$GH_REPO/actions/workflows/release-checks.yml/runs" --method GET \
    -f branch="$branch" -f head_sha="$candidate" -f event=workflow_dispatch -f status=success -F per_page=100 |
    jq -r --arg requested "${SOURCE_RUN_ID:-}" --arg repo "$GH_REPO" --arg branch "$branch" --arg sha "$candidate" '
      [ .workflow_runs[] | select(.head_repository.full_name == $repo and .head_branch == $branch and
        .head_sha == $sha and .event == "workflow_dispatch" and .conclusion == "success" and
        ($requested == "" or (.id | tostring) == $requested)) ][0].id // empty')
  [[ "$run_id" =~ ^[0-9]+$ ]] || fail "No matching successful Release checks run for $branch at $candidate."
  echo "Release candidate verified: https://github.com/$GH_REPO/actions/runs/$run_id" >&2
}

# Check the complete set before moving a tag. download-artifact also checks
# each archive's digest on download, before an uploader sees its contents.
inventory() {
  local version=$1 id=$2
  [[ $id =~ ^[0-9]+$ ]] || fail "Invalid candidate run ID."
  gh api "repos/$GH_REPO/actions/runs/$id/artifacts?per_page=100" |
    jq -e --arg v "$version" '
      [.artifacts[] | select(.expired == false and .size_in_bytes > 0 and
        ((.digest // "") | test("^sha256:[0-9a-f]{64}$"))) | .name] as $live |
      ["desktop-aarch64-apple-darwin", "desktop-x86_64-apple-darwin", "desktop-x86_64-pc-windows-msvc",
       "android-apk", "android-r8-mapping-\($v)", "ios-ipa", "ios-dsyms"] - $live |
      if length == 0 then true else error("Missing or expired candidate packages: " + join(", ")) end
    ' >/dev/null
}

verify_refresh() {
  local tag=$1 sha=$2
  [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ && $sha =~ ^[0-9a-f]{40}$ ]] ||
    fail "Expected a release tag and source commit."
  gh release view "$tag" --repo "$GH_REPO" --json isDraft,isPrerelease |
    jq -e '(.isDraft or .isPrerelease) | not' >/dev/null ||
    fail "$tag must already be a published stable release."
  gh api "repos/$GH_REPO/compare/$sha...main" |
    jq -e '.status == "ahead" or .status == "identical"' >/dev/null ||
    fail "$sha must be on main to refresh $tag."
  verify_candidate "release/${tag#v}" "$sha" "$sha"
}

tag_commit() {
  local tag=$1 object
  [[ $tag =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Expected an existing vX.Y.Z release tag."
  object=$(gh api "repos/$GH_REPO/git/ref/tags/$tag" --jq '.object')
  while [[ $(jq -r '.type' <<< "$object") == tag ]]; do
    object=$(gh api "repos/$GH_REPO/git/tags/$(jq -er '.sha' <<< "$object")" --jq '.object')
  done
  jq -er 'select(.type == "commit") | .sha' <<< "$object"
}

case "$1" in
  version) release_version "$2" ;;
  inventory) inventory "$2" "$3" ;;
  candidate)
    verify_candidate "$2" "$3" "$4"
    inventory "${2#release/}" "$run_id"
    echo "$run_id"
    ;;
  refresh)
    verify_refresh "$2" "$3"
    inventory "${2#v}" "$run_id"
    echo "$run_id"
    ;;
  tag-commit) tag_commit "$2" ;;
  tag|packages)
    tag=$2
    sha=$3
    [[ $(tag_commit "$tag") == "$sha" ]] ||
      fail "$tag does not point to the source commit $sha."
    branch="release/${tag#v}"
    candidate=$(gh api "repos/$GH_REPO/commits/$sha/pulls" --paginate | jq -sr \
      --arg branch "$branch" --arg repo "$GH_REPO" --arg sha "$sha" '
      [ .[][] | select(.merged_at != null and .merge_commit_sha == $sha and
        .base.ref == "main" and .head.repo.full_name == $repo and .head.ref == $branch) ][0].head.sha // empty')
    if [[ -n "$candidate" ]]; then
      verify_candidate "$branch" "$candidate" "$sha"
      source=initial
    else
      verify_refresh "$tag" "$sha"
      source=refresh
    fi
    if [[ $1 == packages ]]; then
      inventory "${tag#v}" "$run_id"
      echo "$run_id"
    else
      echo "$source"
    fi
    ;;
  *) fail "Usage: verify-candidate.sh version BRANCH | candidate BRANCH TESTED_SHA MERGED_SHA | refresh TAG SOURCE_SHA | tag-commit TAG | tag TAG SOURCE_SHA | packages TAG SOURCE_SHA | inventory VERSION RUN_ID" ;;
esac
