#!/usr/bin/env bash
# The one list of files a release consists of, and the check against it.
#
# Usage:
#   release-assets.sh list <version>            required names, then optional ones
#   release-assets.sh sums <version> <dir>      check <dir> and write <dir>/SHA256SUMS
#
# A missing required file or a file on neither list fails. A missing optional
# file only warns. New downloads are added here, first as optional.
#
# The names are what `mahcode update` (crates/mahcode-core/src/release.rs),
# install.sh, install.ps1 and the website download. Do not rename them.
set -euo pipefail

required_assets() {
    local v="$1" target
    for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
        echo "mahcode-$v-$target.tar.gz"
        echo "mahcode-gui-$v-$target.tar.gz"
    done
    echo "mahcode-$v-aarch64-apple-darwin.tar.gz"
    echo "mahcode-app-$v-aarch64-apple-darwin.zip"
    echo "mahcode-$v-x86_64-pc-windows-msvc.zip"
}

optional_assets() {
    # Notarized Mac disk image: only with the Apple secrets, or added by hand.
    echo "mahcode-$1-arm64.dmg"
    # Android app: signed and added by hand, its key is not on GitHub.
    echo "mahcode-$1-android-arm64.apk"
    # Linux packages: each one is published only if it passed its own tests.
    echo "mahcode_$1_amd64.deb"
    echo "mahcode_$1_arm64.deb"
    echo "mahcode-$1-1.x86_64.rpm"
    echo "mahcode-$1-1.aarch64.rpm"
    echo "mahcode-$1-1-x86_64.pkg.tar.zst"
}

warn() {
    echo "::warning title=Release file missing::$1" >&2
    if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
        echo "- $1" >>"$GITHUB_STEP_SUMMARY"
    fi
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

write_sums() {
    local version="$1" dir="$2" name failed=0
    local -a listed=()
    local known
    known="$(required_assets "$version"; optional_assets "$version")"

    while IFS= read -r name; do
        if [[ -s "$dir/$name" ]]; then
            listed+=("$name")
        else
            echo "error: required release file is missing or empty: $name" >&2
            failed=1
        fi
    done < <(required_assets "$version")

    while IFS= read -r name; do
        if [[ -s "$dir/$name" ]]; then
            listed+=("$name")
        else
            warn "$version is released without $name"
        fi
    done < <(optional_assets "$version")

    for name in "$dir"/*; do
        [[ -e "$name" ]] || continue
        name="${name##*/}"
        [[ "$name" == SHA256SUMS ]] && continue
        if ! grep -qxF -- "$name" <<<"$known"; then
            echo "error: unexpected file in the release: $name" >&2
            failed=1
        fi
    done

    [[ "$failed" -eq 0 ]] || return 1
    (cd "$dir" && sha256 "${listed[@]}" >SHA256SUMS)
    echo "Wrote $dir/SHA256SUMS for ${#listed[@]} files"
}

case "${1:-}" in
    list)
        [[ $# -eq 2 ]] || { echo "usage: $0 list <version>" >&2; exit 2; }
        required_assets "$2"
        optional_assets "$2"
        ;;
    sums)
        [[ $# -eq 3 ]] || { echo "usage: $0 sums <version> <dir>" >&2; exit 2; }
        write_sums "$2" "$3"
        ;;
    *)
        echo "usage: $0 list <version> | sums <version> <dir>" >&2
        exit 2
        ;;
esac
