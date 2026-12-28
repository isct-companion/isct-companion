#!/usr/bin/env bash
set -euo pipefail

# Read NUL-separated git paths and print one `<job>=true|false` line for every
# Platform checks job, plus the `deferred=` jobs a Draft run leaves for later,
# so the workflow, its result gate and the PR check board read one decision.
# Unclassified inputs run the baseline checks. The more expensive checks
# follow their source and build inputs.
#   --all    select every area without reading paths
#   --full   use the release suite, including native SDKs and simulator tests
#   --warm   select the caches affected by build input changes
#   --draft  run only fast Linux checks (frontend, rust, core-contracts) and
#            record the remaining selected jobs in `deferred=`
#   --macos-checked  leave out the macOS and iOS jobs, which passed on this
#            same source before it was queued
all=false full=false warm=false draft=false macos_checked=false
for arg; do
  case "$arg" in
    --all) all=true ;;
    --full) full=true ;;
    --warm) warm=true ;;
    --draft) draft=true ;;
    --macos-checked) macos_checked=true ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done

if [[ $full == true || $warm == true ]]; then
  draft=false
fi

selected=' '
areas=(frontend apple windows rust fmt core-contracts ios android-config android campus-map isct-data app-store-tools)
quick_areas=(frontend apple windows rust ios android-config app-store-tools)
rust_areas=(apple windows rust ios)
select_jobs() {
  selected+="$* "
}

if [[ $all == true ]]; then
  if [[ $warm == true ]]; then
    # The scheduled release suite warms the Android SDK and app compile.
    select_jobs "${quick_areas[@]}" core-contracts
  else
    select_jobs "${areas[@]}"
  fi
else
  while IFS= read -r -d '' path; do
    if [[ $warm == true ]]; then
      case "$path" in
        yarn.lock|.yarnrc.yml|package.json|apps/desktop/package.json)
          select_jobs frontend ;;
        apps/android/*.gradle*|apps/android/gradle.properties|apps/android/gradle/*|apps/android/gradlew*|.github/actions/android-build-tools/*)
          select_jobs android android-config ;;
        Cargo.lock|Cargo.toml|*/Cargo.toml|rust-toolchain.toml|.cargo/*)
          select_jobs apple windows rust core-contracts ios android ;;
        .github/workflows/platform-checks.yml|.github/workflows/native-sdk.yml|.github/workflows/warm-caches.yml|.github/actions/rust-caches/*|scripts/checks/route-platform-checks.sh)
          select_jobs "${areas[@]}" ;;
      esac
      continue
    fi
    case "$path" in
      *.rs|Cargo.toml|*/Cargo.toml|rust-toolchain.toml|rustfmt.toml|.rustfmt.toml) select_jobs fmt ;;
    esac
    case "$path" in
      docs/verification/*) select_jobs frontend ;;
      docs/*.md|README.md|README.ja.md|CONTRIBUTING.md|AGENTS.md|CLAUDE.md|.github/pull_request_template.md|.github/ISSUE_TEMPLATE/*|.github/labels.yml|.github/labeler.yml|.github/issue-labeler.yml|.github/workflows/triage-labels.yml|.github/workflows/pr-check-board.yml|scripts/checks/update-pr-check-board.mjs|.project/events.jsonl|.project/compiled.json|.project/layout.json) ;;
      apps/desktop/src/generated/persistence.ts|apps/desktop/tests/harness/timetable-axis.json)
        select_jobs frontend rust core-contracts ;;
      apps/desktop/src/*|apps/desktop/tests/*|apps/desktop/public/*|apps/desktop/index.html)
        select_jobs frontend ;;
      apps/desktop/*|scripts/desktop/*|.github/workflows/desktop-release.yml|.github/workflows/desktop-build.yml)
        select_jobs frontend apple windows ;;
      apps/ios/appstore/*|scripts/app-store/*|resources/app-store/*|.github/workflows/app-store.yml)
        select_jobs app-store-tools ;;
      apps/ios/*|.github/workflows/ios-release.yml|.github/workflows/ios-build.yml|.github/workflows/apple-signing-check.yml)
        select_jobs ios ;;
      apps/android/*|bindings/kotlin/*|scripts/bindings/build-android.mjs|.github/actions/android-build-tools/*|.github/workflows/android-release.yml|.github/workflows/android-build.yml)
        select_jobs android ;;
      scripts/release/attach-mobile-assets.sh)
        select_jobs ios android-config ;;
      apps/apple-widgets/*|apps/apple-shared/*)
        select_jobs apple ios ;;
      # A frontend suite reads this file.
      crates/app-rules/src/school/departments.json)
        select_jobs "${rust_areas[@]}" core-contracts frontend ;;
      crates/app-core/src/campus_map/*|crates/app-rules/src/campus_map.rs|crates/app-core/src/tests/campus_map__*.rs|.github/workflows/campus-map.yml)
        select_jobs rust core-contracts ios android-config campus-map ;;
      crates/app-rules/src/rooms.rs|crates/app-rules/src/schedule/course_rooms.rs|crates/app-local/src/store/course_rooms.rs|crates/app-rules/src/tests/rooms.rs|crates/app-core/src/tests/data__course_rooms.rs|crates/app-local/src/tests/data__course_rooms.rs)
        select_jobs "${rust_areas[@]}" core-contracts isct-data campus-map ;;
      crates/app-ffi/*|scripts/bindings/*|.github/workflows/native-sdk.yml|.github/workflows/platform-checks.yml|scripts/checks/route-platform-checks.sh)
        select_jobs "${areas[@]}" ;;
      .github/workflows/isct-data.yml)
        select_jobs isct-data ;;
      crates/app-jobs/src/public/references.rs|crates/app-jobs/src/public/subscriptions/*|crates/app-jobs/src/tests/jobs__public__references.rs|crates/app-jobs/src/tests/jobs__public__subscriptions__client.rs|\
      crates/app-local/src/store/*|crates/app-local/src/ingest/subscriptions/*|crates/app-local/src/tests/data.rs|crates/app-local/src/tests/jobs__public__subscriptions.rs|crates/app-core/src/read_models/*|crates/app-rules/src/finder/*|crates/app-rules/src/merge/*)
        select_jobs "${rust_areas[@]}" core-contracts isct-data ;;
      crates/*|Cargo.lock|Cargo.toml|rust-toolchain.toml|.cargo/*)
        select_jobs "${rust_areas[@]}" core-contracts
        if [[ $path == Cargo.lock || $path == Cargo.toml || $path == */Cargo.toml ]]; then
          select_jobs android
        fi ;;
      *)
        select_jobs "${quick_areas[@]}" ;;
    esac
  done
fi
if [[ $full == true ]] && [[ $selected != ' ' ]]; then
  select_jobs "${areas[@]}"
fi

has() {
  [[ "$selected" == *" $1 "* ]] && echo true || echo false
}
quick() {
  [[ $full == false ]] && has "$1" || echo false
}

frontend=$(has frontend)
apple=$(has apple)
windows=$(has windows)
app_store_tools=$(has app-store-tools)
rust=$(quick rust)
fmt=$(has fmt)
core_contracts=$(quick core-contracts)
ios_types=$(quick ios)
native_ios=false
native_android=$(has android)
android_config=false
if [[ $full == true ]]; then native_ios=$(has ios); fi
# Kotlin compilation evaluates Gradle itself. During prewarming, populate the
# separate lightweight configuration cache when its inputs have changed too.
if [[ $full == false && ( $native_android == false || $warm == true ) ]]; then
  android_config=$(has android-config)
fi
native_sdk=false
if [[ $native_ios == true || $native_android == true ]]; then native_sdk=true; fi
campus_map=$([[ $full == true ]] && has campus-map || echo false)
isct_data=$(has isct-data)

if [[ $macos_checked == true ]]; then apple=false ios_types=false; fi

deferred=
if [[ $draft == true ]]; then
  for pair in \
    "apple:$apple" \
    "windows:$windows" \
    "ios-types:$ios_types" \
    "android-config:$android_config" \
    "native-android:$native_android" \
    "native-ios:$native_ios" \
    "isct-data:$isct_data" \
    "campus-map:$campus_map" \
    "app-store-tools:$app_store_tools"; do
    key="${pair%%:*}"
    val="${pair#*:}"
    if [[ $val == true ]]; then
      deferred+="${deferred:+,}$key"
    fi
  done
  apple=false
  windows=false
  ios_types=false
  android_config=false
  native_sdk=false
  native_ios=false
  native_android=false
  isct_data=false
  campus_map=false
  app_store_tools=false
fi

printf '%s=%s\n' \
  frontend "$frontend" \
  apple "$apple" \
  windows "$windows" \
  app-store-tools "$app_store_tools" \
  rust "$rust" \
  fmt "$fmt" \
  core-contracts "$core_contracts" \
  ios-types "$ios_types" \
  android-config "$android_config" \
  native-sdk "$native_sdk" \
  native-ios "$native_ios" \
  native-android "$native_android" \
  campus-map "$campus_map" \
  isct-data "$isct_data" \
  deferred "$deferred"
