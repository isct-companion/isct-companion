#!/usr/bin/env bash
set -euo pipefail

# Update the Isct-Data revision and the digest together when changing the sample.
revision=fbc21733caf08841030cb5b724d1a9693fab2240
sha256=84528c2e8ef2e188a045c33b78e4431ce3b27640b18079ae4affe84db050fd59
url="https://raw.githubusercontent.com/isct-companion/Isct-Data/$revision/exam/undergraduate/2026-3q.json"

destination=${1:?Usage: fetch-exam-feed.sh <destination>}
download=$(mktemp "$destination.XXXXXX")
trap 'rm -f -- "$download"' EXIT
curl -fsSL --retry 3 --retry-all-errors "$url" -o "$download"
printf '%s  %s\n' "$sha256" "$download" | shasum -a 256 -c -
mv -- "$download" "$destination"
