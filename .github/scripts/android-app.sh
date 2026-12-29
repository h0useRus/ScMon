#!/usr/bin/env bash
# Whether ScCoPilot for Android has to be built for this release: only if something it is made
# from changed since the last release that has its APK. A final release always has one, as the
# website links to it: the earlier file if that is a final one's and nothing changed.
#
#   android-app.sh BRANCH           prints build=true|false and tag=<the release the last APK was built for>
#   android-app.sh --of TAG         prints the release whose APK is the newest one as of TAG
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

# The newest release with the APK, up to the release $1 if given: its tag, whether it is an alpha,
# and the release this very file was built for (a final release may hold an earlier one's).
newest() {
  UNTIL="${1:-}" gh api "repos/${GITHUB_REPOSITORY:-h0useRus/ScMon}/releases?per_page=100" --jq '
    (if env.UNTIL == "" then null
     else ([.[] | select(.tag_name == env.UNTIL) | .published_at][0] // error("no release " + env.UNTIL))
     end) as $end
    | [.[] | select(.draft | not) | select($end == null or .published_at <= $end)
           | . + {apk: ([.assets[] | select(.name == "ScCoPilot.apk" and .state == "uploaded")][0])}
           | select(.apk)]
    | sort_by(.published_at) | last as $new
    | if $new == null then empty else
        ([.[] | select($new.apk.digest != null and .apk.digest == $new.apk.digest)][0] // $new) as $first
        | "\($new.prerelease) \($first.tag_name)"
      end'
}

if [ "${1:-}" = "--of" ]; then
  found=$(newest "$2")
  echo "${found#* }"
  exit 0
fi

prerelease=""; tag=""
found=$(newest) || found=""
if [ -n "$found" ]; then read -r prerelease tag <<< "$found"; fi

build=true
if [ -z "$tag" ] || ! git rev-parse -q --verify "refs/tags/$tag^{commit}" > /dev/null; then
  tag=""
  echo "No earlier release with the APK found: building it." >&2
elif [ "$1" = "main" ] && [ "$prerelease" = "true" ]; then
  # Never an older file than the alphas': Android refuses to go back to a lower version code.
  echo "The newest APK is an alpha's ($tag): building the final one." >&2
elif git diff --quiet "refs/tags/$tag" HEAD -- "${paths[@]}"; then
  build=false
  echo "Nothing changed in the Android app since $tag." >&2
else
  echo "Changed in the Android app since $tag:" >&2
  git diff --stat "refs/tags/$tag" HEAD -- "${paths[@]}" >&2
fi
echo "build=$build"
echo "tag=$tag"
