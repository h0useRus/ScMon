#!/usr/bin/env bash
# Whether ScCoPilot for Android has to be built for this release: only if something it is made
# from changed since the last release that has its APK. A final release compares with the final
# one before it: its APK is what the website links to, so it always has one, the earlier file if
# nothing changed.
#
#   android-app.sh BRANCH           prints build=true|false and tag=<the release with the APK>
#   android-app.sh --check FILE.d   fails if the app was built from a file that is not in `paths`
#                                   (FILE.d: what cargo writes next to the library)
set -euo pipefail

# What the app is made from. Cargo.lock counts whole: a needless build is better than a missed one.
paths=(
  crates/sccopilot crates/scmon-model crates/scmon-client crates/sc-ui crates/sc-voice
  crates/scmon/src/icon_art.rs
  lang/sccopilot assets/icon assets/body
  tools/android
  Cargo.toml Cargo.lock rust-toolchain.toml
)

if [ "${1:-}" = "--check" ]; then
  root=$(git rev-parse --show-toplevel)
  known=$(git ls-files -- "${paths[@]}")
  # "library: file file ...", absolute paths; what is generated in target/ is not in git.
  used=$(sed 's/^[^:]*[^\\]: //' "$2" | tr ' ' '\n' | sed "s|^$root/||" | sort -u)
  used=$(git ls-files -- $used | sort -u)
  if [ -z "$used" ]; then
    echo "::error::No source files in $2." >&2
    exit 1
  fi
  missing=$(grep -vxFf <(printf '%s\n' "$known") <<< "$used" || true)
  if [ -n "$missing" ]; then
    echo "::error::The Android app is made from files that android-app.sh does not list:" $missing >&2
    exit 1
  fi
  echo "$(wc -l <<< "$used") source files, all listed." >&2
  exit 0
fi

final=false
if [ "$1" = "main" ]; then final=true; fi
tag=$(gh api "repos/${GITHUB_REPOSITORY:-h0useRus/ScMon}/releases?per_page=100" --jq "
  [.[] | select(.draft | not) | select(($final | not) or (.prerelease | not))
       | select(any(.assets[]; .name == \"ScCoPilot.apk\" and .state == \"uploaded\"))]
  | sort_by(.published_at) | last | .tag_name // \"\"") || tag=""

build=true
if [ -z "$tag" ] || ! git rev-parse -q --verify "refs/tags/$tag^{commit}" > /dev/null; then
  tag=""
  echo "No earlier release with the APK found: building it." >&2
elif git diff --quiet "refs/tags/$tag" HEAD -- "${paths[@]}"; then
  build=false
  echo "Nothing changed in the Android app since $tag." >&2
else
  echo "Changed in the Android app since $tag:" >&2
  git diff --stat "refs/tags/$tag" HEAD -- "${paths[@]}" >&2
fi
echo "build=$build"
echo "tag=$tag"
