#!/usr/bin/env bash
# Add a file that was built by hand to an existing release, with its line in
# SHA256SUMS. Run it wherever the file was built:
#
#   ./scripts/release-add-file.sh target/rune-app/macos/mahcode-<version>-arm64.dmg
#   ./scripts/release-add-file.sh target/rune-app/android/mahcode-<version>-android-arm64.apk
#
# An APK is uploaded only when it is signed with a real key (not a debug key)
# and is dev.mahcode.app of the version in its name. That needs `apksigner` and
# `aapt2` of the Android build tools: on PATH, or under ANDROID_HOME.
# GH_REPO selects another repository than this checkout's.
set -euo pipefail

die() {
    echo "error: $*" >&2
    exit 1
}
usage() {
    echo "usage: $0 <mahcode-<version>-arm64.dmg | mahcode-<version>-android-arm64.apk>" >&2
    exit 2
}

[[ $# -eq 1 && -f "$1" ]] || usage
file="$1"
name="$(basename "$file")"
if [[ "$name" =~ ^mahcode-([0-9]+\.[0-9]+\.[0-9]+)-arm64\.dmg$ ]]; then
    kind=dmg
elif [[ "$name" =~ ^mahcode-([0-9]+\.[0-9]+\.[0-9]+)-android-arm64\.apk$ ]]; then
    kind=apk
else
    echo "error: the file must be named mahcode-<version>-arm64.dmg or mahcode-<version>-android-arm64.apk, not $name" >&2
    exit 2
fi
version="${BASH_REMATCH[1]}"
tag="v$version"

# A build tool: on PATH, else in the newest build tools of the SDK.
android_tool() {
    local sdk found="" dir
    if command -v "$1" >/dev/null 2>&1; then
        command -v "$1"
        return
    fi
    for sdk in ${ANDROID_HOME:+"$ANDROID_HOME"} ${ANDROID_SDK_ROOT:+"$ANDROID_SDK_ROOT"} \
        "$HOME/Library/Android/sdk" "$HOME/Android/Sdk" "$HOME/.local/share/android-sdk"; do
        while IFS= read -r dir; do
            [[ ! -x "$dir/$1" ]] || found="$dir/$1"
        done < <(printf '%s\n' "$sdk"/build-tools/* | sort -V)
        if [[ -n "$found" ]]; then
            echo "$found"
            return
        fi
    done
    die "'$1' not found, so the APK cannot be checked and nothing was uploaded. Install the Android build tools and set ANDROID_HOME."
}

check_apk() {
    local apksigner aapt2 certs badging package
    apksigner="$(android_tool apksigner)"
    aapt2="$(android_tool aapt2)"

    certs="$("$apksigner" verify --print-certs "$file" 2>&1)" ||
        die "$name is not properly signed (apksigner says): $certs"
    grep -q 'certificate DN:' <<<"$certs" || die "apksigner named no certificate for $name"
    # The Android SDK's debug key, and the one `rune android build` makes.
    ! grep -qE 'certificate DN:.*CN=(Android|Rune) Debug(,|$)' <<<"$certs" ||
        die "$name is signed with a debug key. Sign it with the release key (RUNE_ANDROID_*)."

    badging="$("$aapt2" dump badging "$file")" || die "aapt2 cannot read $name"
    package="$(grep '^package:' <<<"$badging")" || die "no package line in $name"
    [[ "$package" == *" name='dev.mahcode.app' "* ]] ||
        die "$name is not dev.mahcode.app (build it with --final): $package"
    [[ "$package" == *" versionName='$version'"* ]] ||
        die "$name does not hold version $version: $package"
}

[[ "$kind" != apk ]] || check_apk

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mkdir -p "$root/.tmp"
work="$(mktemp -d "$root/.tmp/add-file.XXXXXX")"
trap 'rm -rf "$work"' EXIT

gh release download "$tag" --pattern SHA256SUMS --dir "$work"
if command -v sha256sum >/dev/null 2>&1; then sha=(sha256sum); else sha=(shasum -a 256); fi
digest="$("${sha[@]}" "$file" | awk '{ print $1 }')"
awk -v name="$name" '$2 != name' "$work/SHA256SUMS" >"$work/sums"
echo "$digest  $name" >>"$work/sums"
mv "$work/sums" "$work/SHA256SUMS"

gh release upload "$tag" "$file" "$work/SHA256SUMS" --clobber
echo "Added $name to $tag"
