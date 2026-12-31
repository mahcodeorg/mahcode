#!/usr/bin/env bash
# Add a notarized disk image to an existing release by hand, with its line in
# SHA256SUMS. Run it wherever the DMG was built:
#
#   ./scripts/release-add-dmg.sh target/rune-app/macos/mahcode-<version>-arm64.dmg
#
# GH_REPO selects another repository than this checkout's.
set -euo pipefail

[[ $# -eq 1 && -f "$1" ]] || { echo "usage: $0 <mahcode-<version>-arm64.dmg>" >&2; exit 2; }
dmg="$1"
name="$(basename "$dmg")"
[[ "$name" =~ ^mahcode-([0-9]+\.[0-9]+\.[0-9]+)-arm64\.dmg$ ]] ||
    { echo "error: the file must be named mahcode-<version>-arm64.dmg, not $name" >&2; exit 2; }
tag="v${BASH_REMATCH[1]}"

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mkdir -p "$root/.tmp"
work="$(mktemp -d "$root/.tmp/add-dmg.XXXXXX")"
trap 'rm -rf "$work"' EXIT

gh release download "$tag" --pattern SHA256SUMS --dir "$work"
if command -v sha256sum >/dev/null 2>&1; then sha=(sha256sum); else sha=(shasum -a 256); fi
digest="$("${sha[@]}" "$dmg" | awk '{ print $1 }')"
awk -v name="$name" '$2 != name' "$work/SHA256SUMS" >"$work/sums"
echo "$digest  $name" >>"$work/sums"
mv "$work/sums" "$work/SHA256SUMS"

gh release upload "$tag" "$dmg" "$work/SHA256SUMS" --clobber
echo "Added $name to $tag"
