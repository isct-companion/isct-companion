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

verify_tree() {
  local candidate_tree release_tree
  candidate_tree=$(commit_tree "$1")
  release_tree=$(commit_tree "$2")
  [[ -n "$candidate_tree" && "$candidate_tree" == "$release_tree" ]] ||
    fail "Merged source differs from the release candidate. Update the release branch from main and verify the resulting release content."
}

# A release PR builds GitHub's test merge. Its first parent is main, just
# like the final squash commit. The version comparison survives tag moves
# and retries, so a refresh can never turn into an App Store submission.
release_kind() {
  local version=$1 sha=$2 previous
  [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $sha =~ ^[0-9a-f]{40}$ ]] || fail "Invalid version or commit."
  previous=$(git show "$sha^1:package.json" 2>/dev/null ||
    gh api -H "Accept: application/vnd.github.raw+json" "repos/$GH_REPO/contents/package.json?ref=$sha^1")
  previous=$(jq -er '.version | select(test("^[0-9]+([.][0-9]+){2}$"))' <<< "$previous")
  if [[ $previous == "$version" ]]; then
    gh release view "v$version" --repo "$GH_REPO" --json isDraft,isPrerelease |
      jq -e '.isDraft == false and .isPrerelease == false' >/dev/null ||
      fail "v$version must already be a published stable release."
    echo refresh
  else
    jq -en --arg old "$previous" --arg new "$version" '
      def parts: split(".") | map(tonumber);
      ($new | parts) > ($old | parts)' >/dev/null || fail "Cannot release $version over $previous."
    echo initial
  fi
}

# Sets run_id to the run that passed for PR $4, ready and into main, at $3.
find_run() {
  local head_repo=$1 branch=$2 candidate=$3 pr=$4
  # GitHub clears workflow_runs[].pull_requests after branch deletion.
  # The run-name prefix in platform-checks.yml binds the ready PR and base.
  run_id=$(gh api "repos/$GH_REPO/actions/workflows/platform-checks.yml/runs" --method GET \
    -f branch="$branch" -f head_sha="$candidate" -f event=pull_request -f status=success -F per_page=100 |
    jq -r --arg requested "${SOURCE_RUN_ID:-}" --arg repo "$head_repo" --arg branch "$branch" \
      --arg sha "$candidate" --arg title "PR #$pr Ready → main · " '
      [ .workflow_runs[] | select(.head_repository.full_name == $repo and .head_branch == $branch and
        .head_sha == $sha and .event == "pull_request" and .conclusion == "success" and
        (.display_title | startswith($title)) and
        ($requested == "" or (.id | tostring) == $requested)) ][0].id // empty')
  [[ "$run_id" =~ ^[0-9]+$ ]] || fail "No matching successful PR #$pr build for $branch at $candidate."
}

verify_candidate() {
  local branch=$1 candidate=$2 release_sha=$3 pr=$4
  release_version "$branch" >/dev/null
  [[ $pr =~ ^[1-9][0-9]*$ ]] || fail "Expected a release PR number."
  verify_tree "$candidate" "$release_sha"
  find_run "$GH_REPO" "$branch" "$candidate" "$pr"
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

# This repository queues one PR per merge group. Recheck the artifacts
# here in case main moved or they expired while the PR waited for review.
verify_queue() {
  local ref=$1 sha=$2 pr pull branch
  [[ $ref =~ ^gh-readonly-queue/main/pr-([0-9]+)- ]] || return 0
  pr=${BASH_REMATCH[1]}
  pull=$(gh api "repos/$GH_REPO/pulls/$pr")
  branch=$(jq -er '.head.ref' <<< "$pull")
  [[ $branch == release/* ]] || return 0
  jq -e --arg repo "$GH_REPO" '.head.repo.full_name == $repo and .base.ref == "main"' <<< "$pull" >/dev/null
  verify_candidate "$branch" "$(jq -er '.head.sha' <<< "$pull")" "$sha" "$pr"
  inventory "${branch#release/}" "$run_id"
}

# Succeeds when the queued PR already passed its checks as the very source the
# queue would test again. Its head must hold the commit it is queued on: then
# whatever main was when its run merged the two, the result was the head's tree.
verify_checked() {
  local ref=$1 sha=$2 pr pull head_repo branch candidate base behind head_tree queued_tree
  [[ $ref =~ ^gh-readonly-queue/main/pr-([0-9]+)- ]] || fail "Expected a merge group for main, got $ref."
  pr=${BASH_REMATCH[1]}
  pull=$(gh api "repos/$GH_REPO/pulls/$pr")
  head_repo=$(jq -er '.head.repo.full_name' <<< "$pull")
  branch=$(jq -er '.head.ref' <<< "$pull")
  candidate=$(jq -er '.head.sha' <<< "$pull")
  base=$(git rev-parse --verify "$sha^1")
  behind=$(gh api "repos/$GH_REPO/compare/$base...$candidate" --jq '.behind_by')
  [[ $behind == 0 ]] || fail "PR #$pr does not hold the commit it is queued on."
  head_tree=$(commit_tree "$candidate")
  queued_tree=$(commit_tree "$sha")
  [[ -n $head_tree && $head_tree == "$queued_tree" ]] || fail "The queued source differs from PR #$pr."
  find_run "$head_repo" "$branch" "$candidate" "$pr"
  echo "PR #$pr was checked as queued: https://github.com/$GH_REPO/actions/runs/$run_id" >&2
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
  tree) verify_tree "$2" "$3" ;;
  kind) release_kind "$2" "$3" ;;
  queue) verify_queue "$2" "$3" ;;
  checked) verify_checked "$2" "$3" ;;
  candidate)
    verify_candidate "$2" "$3" "$4" "$5"
    inventory "${2#release/}" "$run_id"
    echo "$run_id"
    ;;
  tag-commit) tag_commit "$2" ;;
  tag|packages)
    tag=$2
    sha=$3
    [[ $(tag_commit "$tag") == "$sha" ]] ||
      fail "$tag does not point to the source commit $sha."
    branch="release/${tag#v}"
    pull=$(gh api "repos/$GH_REPO/commits/$sha/pulls" --paginate | jq -sc \
      --arg branch "$branch" --arg repo "$GH_REPO" --arg sha "$sha" '
      [ .[][] | select(.merged_at != null and .merge_commit_sha == $sha and
        .base.ref == "main" and .head.repo.full_name == $repo and .head.ref == $branch) ][0] // empty')
    if [[ -z "$pull" && $1 == tag ]]; then
      # App Store uses main's verifier even for a pre-PR refresh. This
      # read-only compatibility path never selects packages or moves a tag.
      [[ $(release_kind "${tag#v}" "$sha") == refresh ]] || fail "Missing release PR."
      gh api "repos/$GH_REPO/compare/$sha...main" |
        jq -e '.status == "ahead" or .status == "identical"' >/dev/null
      gh api "repos/$GH_REPO/actions/workflows/release-checks.yml/runs" --method GET \
        -f branch="$branch" -f head_sha="$sha" -f event=workflow_dispatch -f status=success |
        jq -e --arg repo "$GH_REPO" 'any(.workflow_runs[]; .head_repository.full_name == $repo)' >/dev/null
      echo refresh
      exit 0
    fi
    [[ -n "$pull" ]] || fail "Missing merged release PR for $tag."
    verify_candidate "$branch" "$(jq -er '.head.sha' <<< "$pull")" "$sha" "$(jq -er '.number' <<< "$pull")"
    if [[ $1 == packages ]]; then
      inventory "${tag#v}" "$run_id"
      echo "$run_id"
    else
      release_kind "${tag#v}" "$sha"
    fi
    ;;
  *) fail "Expected version, tree, kind, queue, checked, candidate, tag-commit, tag, packages or inventory." ;;
esac
