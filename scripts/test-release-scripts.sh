#!/usr/bin/env bash
# Tests of the release scripts (release-assets, release-prepare, release-publish,
# release-add-file) against a fake `gh` and a local git "origin". Touches nothing
# on GitHub. Run by ci.yml.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mkdir -p "$root/.tmp"
tmp="$(mktemp -d "$root/.tmp/release-test.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/bin"
cat >"$tmp/bin/gh" <<'FAKE'
#!/usr/bin/env bash
# Releases live in $FAKE_STATE/<id>/{tag,draft,assets/}; $FAKE_STATE/latest
# holds the latest tag. FAKE_FAIL makes one step fail.
set -euo pipefail
S="$FAKE_STATE"
echo "gh $*" >>"$S/log"
by_tag() {
    local d
    for d in "$S"/[0-9]*; do
        [[ -d "$d" && "$(cat "$d/tag")" == "$1" ]] && { echo "$d"; return 0; }
    done
    echo "release not found" >&2
    return 1
}
arg_after() {
    local want="$1"
    shift
    while [[ $# -gt 1 ]]; do
        [[ "$1" == "$want" ]] && { echo "$2"; return; }
        shift
    done
}
case "$1" in
api)
    shift
    if [[ "$1" == "-X" ]]; then
        rm -rf "$S/${3##*/}"
        exit 0
    fi
    case "$1" in
    */actions/workflows/ci.yml/runs*) echo "${FAKE_CI-completed success}" ;;
    */releases/generate-notes) echo "notes" ;;
    */releases/latest)
        [[ -f "$S/latest" ]] || exit 1
        cat "$S/latest"
        ;;
    */releases\?*)
        tag="$(sed -E 's/.*tag_name == "([^"]*)".*/\1/' <<<"$*")"
        for d in "$S"/[0-9]*; do
            [[ -d "$d" && "$(cat "$d/tag")" == "$tag" ]] && echo "${d##*/} $(cat "$d/draft")" || true
        done
        ;;
    *) echo "fake gh: unknown api $1" >&2; exit 1 ;;
    esac
    ;;
release)
    verb="$2"
    tag="$3"
    shift 3
    case "$verb" in
    create)
        n=1
        while [[ -e "$S/$n" ]]; do n=$((n + 1)); done
        mkdir -p "$S/$n/assets"
        echo "$tag" >"$S/$n/tag"
        echo true >"$S/$n/draft"
        ;;
    upload)
        d="$(by_tag "$tag")"
        for f in "$@"; do
            [[ "$f" == --clobber ]] && continue
            cp "$f" "$d/assets/"
            if [[ "${FAKE_FAIL:-}" == upload ]]; then echo "upload failed" >&2; exit 1; fi
            if [[ "${FAKE_FAIL:-}" == truncate ]]; then echo x >"$d/assets/${f##*/}"; fi
        done
        ;;
    view)
        d="$(by_tag "$tag")"
        for f in "$d"/assets/*; do
            [[ -e "$f" ]] || continue
            if [[ "$*" == *.state* ]]; then
                echo "${f##*/} $(wc -c <"$f" | tr -d ' ') uploaded"
            else
                echo "${f##*/}"
            fi
        done
        ;;
    download)
        d="$(by_tag "$tag")"
        cp "$d/assets/$(arg_after --pattern "$@")" "$(arg_after --dir "$@")/"
        ;;
    edit)
        d="$(by_tag "$tag")"
        if [[ "${FAKE_FAIL:-}" == edit ]]; then echo "edit failed" >&2; exit 1; fi
        echo false >"$d/draft"
        [[ "$*" != *--latest=true* ]] || echo "$tag" >"$S/latest"
        ;;
    esac
    ;;
esac
FAKE
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH"
export GITHUB_REPOSITORY=example/project
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@example.invalid
export GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@example.invalid
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
unset GITHUB_STEP_SUMMARY

passed=0
ok() {
    passed=$((passed + 1))
    echo "ok: $1"
}
die() {
    echo "FAILED: $1" >&2
    [[ ! -f "$tmp/out" ]] || cat "$tmp/out" >&2
    exit 1
}
run() { "$@" >"$tmp/out" 2>&1; }
says() { grep -qF -- "$1" "$tmp/out"; }

# A small project: the real release scripts, a stand-in for version.sh.
new_project() {
    rm -rf "$tmp/origin.git" "$tmp/repo" "$tmp/other" "$tmp/state" "$tmp/dist" "$tmp"/dist.work.*
    mkdir -p "$tmp/state" "$tmp/repo/scripts"
    export FAKE_STATE="$tmp/state"
    git init -q --bare -b main "$tmp/origin.git"
    git init -q -b main "$tmp/repo"
    cp "$root"/scripts/release-{assets,prepare,publish}.sh "$tmp/repo/scripts/"
    cat >"$tmp/repo/scripts/version.sh" <<'VERSION'
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "$1" in
bump)
    IFS=. read -r a b c <VERSION
    [[ "$2" == current ]] || echo "$a.$((b + 1)).0" >VERSION
    echo "$(($(cat BUILD_NUMBER) + 1))" >BUILD_NUMBER
    ;;
esac
VERSION
    chmod +x "$tmp/repo/scripts/"*.sh
    echo 1.0.0 >"$tmp/repo/VERSION"
    echo 7 >"$tmp/repo/BUILD_NUMBER"
    echo code >"$tmp/repo/code"
    git -C "$tmp/repo" add -A
    git -C "$tmp/repo" commit -q -m first
    git -C "$tmp/repo" remote add origin "$tmp/origin.git"
    git -C "$tmp/repo" push -q origin main main:refs/tags/v1.0.0
    cd "$tmp/repo"
    base="$(git rev-parse HEAD)"
}

fake_dist() {
    local version="$1" name
    rm -rf "$tmp/dist"
    mkdir -p "$tmp/dist"
    while IFS= read -r name; do
        case "$name" in
        *.dmg | *.apk | *.deb | *.rpm | *.zst) ;; # optional
        *) echo "content of $name" >"$tmp/dist/$name" ;;
        esac
    done < <("$root/scripts/release-assets.sh" list "$version")
}

prepare() { GITHUB_REF=refs/heads/main ./scripts/release-prepare.sh minor "$tmp/state/release.bundle"; }
publish() { ./scripts/release-publish.sh "$tmp/dist" "$@"; }
ready() {
    new_project
    run prepare || die "prepare"
    commit="$(git rev-parse HEAD)"
    fake_dist 1.1.0
}
origin() { git -C "$tmp/origin.git" rev-parse -q --verify "$1" || true; }
public() { grep -lx false "$tmp"/state/[0-9]*/draft 2>/dev/null | wc -l | tr -d ' '; }
releases() { find "$tmp/state" -mindepth 1 -maxdepth 1 -type d | wc -l | tr -d ' '; }
move_main() {
    git clone -q "$tmp/origin.git" "$tmp/other"
    echo "$2" >"$tmp/other/$1"
    git -C "$tmp/other" commit -q -am moved
    git -C "$tmp/other" push -q origin main
}

# --- the asset list
fake_dist 1.1.0
run "$root/scripts/release-assets.sh" sums 1.1.0 "$tmp/dist" || die "complete set"
says "without mahcode-1.1.0-arm64.dmg" || die "no warning for the missing DMG"
[[ "$(wc -l <"$tmp/dist/SHA256SUMS" | tr -d ' ')" == 7 ]] || die "7 checksums"
(cd "$tmp/dist" && sha256sum -c --quiet SHA256SUMS) || die "checksums match"
ok "a complete set gets checksums; a missing DMG only warns"
echo image >"$tmp/dist/mahcode-1.1.0-arm64.dmg"
run "$root/scripts/release-assets.sh" sums 1.1.0 "$tmp/dist" || die "with DMG"
grep -q 'mahcode-1.1.0-arm64.dmg' "$tmp/dist/SHA256SUMS" || die "DMG not listed"
ok "a DMG is listed in SHA256SUMS"
says "without mahcode-1.1.0-android-arm64.apk" || die "no warning for the missing APK"
echo apk >"$tmp/dist/mahcode-1.1.0-android-arm64.apk"
run "$root/scripts/release-assets.sh" sums 1.1.0 "$tmp/dist" || die "with an APK"
grep -q 'mahcode-1.1.0-android-arm64.apk' "$tmp/dist/SHA256SUMS" || die "APK not listed"
ok "an APK is optional and listed in SHA256SUMS"
echo package >"$tmp/dist/mahcode_1.1.0_amd64.deb"
run "$root/scripts/release-assets.sh" sums 1.1.0 "$tmp/dist" || die "with a package"
grep -q 'mahcode_1.1.0_amd64.deb' "$tmp/dist/SHA256SUMS" || die "package not listed"
says "without mahcode_1.1.0_arm64.deb" || die "no warning for a missing package"
ok "a package that passed is listed; a missing one only warns"
echo junk >"$tmp/dist/junk"
! run "$root/scripts/release-assets.sh" sums 1.1.0 "$tmp/dist" || die "junk accepted"
ok "an unknown file fails"
rm "$tmp/dist/junk"
for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
    grep -q "  mahcode-gui-1.1.0-$target.tar.gz$" "$tmp/dist/SHA256SUMS" || die "Linux app not listed"
    mv "$tmp/dist/mahcode-gui-1.1.0-$target.tar.gz" "$tmp/app-archive"
    ! run "$root/scripts/release-assets.sh" sums 1.1.0 "$tmp/dist" || die "missing Linux app accepted"
    says "mahcode-gui-1.1.0-$target.tar.gz" || die "does not name the missing Linux app"
    mv "$tmp/app-archive" "$tmp/dist/mahcode-gui-1.1.0-$target.tar.gz"
done
ok "both Linux app archives are required"
rm "$tmp/dist/mahcode-1.1.0-x86_64-pc-windows-msvc.zip"
! run "$root/scripts/release-assets.sh" sums 1.1.0 "$tmp/dist" || die "missing Windows archive accepted"
says "windows-msvc.zip" || die "does not name the missing file"
ok "a missing required file fails"

# --- prepare
new_project
! run env GITHUB_REF=refs/heads/other ./scripts/release-prepare.sh minor "$tmp/state/b" || die "other branch"
says "main only" || die "message"
ok "only main can be released"
for state in "completed failure" "in_progress null" ""; do
    ! FAKE_CI="$state" run prepare || die "released with ci '$state'"
    [[ "$(git rev-parse HEAD)" == "$base" ]] || die "committed with ci '$state'"
done
ok "a red, running or missing ci stops the release"
git push -q origin "$base:refs/tags/v1.1.0"
! run prepare || die "existing tag"
ok "an existing tag stops the release"
new_project
git push -q origin ":refs/tags/v1.0.0"
! run prepare || die "skipped an unreleased version"
says "Choose 'current'" || die "message"
[[ "$(git rev-parse HEAD)" == "$base" ]] || die "committed"
ok "a version that is not released yet cannot be skipped"
GITHUB_REF=refs/heads/main run ./scripts/release-prepare.sh current "$tmp/state/b" || die "current"
[[ "$(git show HEAD:VERSION) $(git show HEAD:BUILD_NUMBER)" == "1.0.0 8" ]] || die "current: version or build"
ok "current keeps the version and raises the build number"
new_project
! GITHUB_REF=refs/heads/main run ./scripts/release-prepare.sh current "$tmp/state/b" || die "released twice"
says "already exists" || die "message"
ok "current cannot release a version twice"
ready
[[ "$(origin main)" == "$base" && -z "$(origin v1.1.0)" ]] || die "prepare pushed something"
git clone -q --depth 1 "file://$tmp/origin.git" "$tmp/other"
git -C "$tmp/other" fetch -q "$tmp/state/release.bundle" HEAD
[[ "$(git -C "$tmp/other" rev-parse FETCH_HEAD)" == "$commit" ]] || die "bundle"
ok "prepare pushes nothing; its bundle gives a shallow checkout the commit"

# --- publish
ready
run publish --push || die "publish"
[[ "$(origin main)" == "$commit" && "$(origin 'v1.1.0^{}')" == "$commit" ]] || die "main and tag"
[[ "$(public)" == 1 && "$(cat "$tmp/state/latest")" == v1.1.0 ]] || die "public and latest"
[[ "$(find "$tmp"/state/1/assets -type f | wc -l | tr -d ' ')" == 8 ]] || die "8 assets"
ok "publish: draft, upload, push, public and latest"
run publish --push || die "second run"
says "already published" || die "second run message"
[[ "$(releases)" == 1 ]] || die "second release"
ok "running it again changes nothing"

for failure in upload truncate; do
    ready
    ! FAKE_FAIL=$failure run publish --push || die "$failure accepted"
    [[ "$(public)" == 0 && "$(origin main)" == "$base" && -z "$(origin v1.1.0)" ]] || die "$failure left traces"
    run publish --push || die "rerun after $failure"
    [[ "$(releases)" == 1 && "$(public)" == 1 ]] || die "rerun after $failure: releases"
    ok "a failed $failure publishes and pushes nothing; a rerun completes"
done

ready
! FAKE_FAIL=edit run publish --push || die "edit"
[[ "$(public)" == 0 && "$(origin 'v1.1.0^{}')" == "$commit" ]] || die "edit state"
run publish --push || die "rerun after edit"
[[ "$(releases)" == 1 && "$(public)" == 1 && "$(origin main)" == "$commit" ]] || die "after rerun"
ok "a failure after the push is completed by a rerun"

ready
move_main code newer
moved="$(origin main)"
run publish --push || die "moved main"
[[ "$(origin 'v1.1.0^{}')" == "$commit" ]] || die "tag is not the tested commit"
git -C "$tmp/origin.git" merge-base --is-ancestor "$commit" main || die "main lacks the version commit"
git -C "$tmp/origin.git" merge-base --is-ancestor "$moved" main || die "main lost the other commit"
[[ "$(git -C "$tmp/origin.git" show main:VERSION)" == 1.1.0 ]] || die "VERSION on main"
ok "main moved: merged, tag on the tested commit"

ready
move_main VERSION 9.9.9
moved="$(origin main)"
! run publish --push || die "version conflict accepted"
[[ "$(public)" == 0 && "$(origin main)" == "$moved" && -z "$(origin v1.1.0)" ]] || die "conflict traces"
ok "another version on main stops the release"

ready
printf '#!/bin/sh\nexit 1\n' >"$tmp/origin.git/hooks/pre-receive"
chmod +x "$tmp/origin.git/hooks/pre-receive"
! run publish --push || die "rejected push accepted"
[[ "$(public)" == 0 && "$(origin main)" == "$base" && -z "$(origin v1.1.0)" ]] || die "rejected traces"
ok "a rejected push leaves no public release and no tag"

ready
git push -q origin "$base:refs/tags/v1.1.0"
! run publish --push || die "foreign tag accepted"
[[ "$(releases)" == 0 ]] || die "draft made"
ok "a tag on another commit stops before the draft"

# A tag pushed by scripts/release.sh.
ready
! run publish || die "published without a tag"
git push -q origin "$commit:refs/heads/main"
git tag -a v1.1.0 -m release && git push -q origin v1.1.0
run publish || die "tag mode"
[[ "$(public)" == 1 ]] || die "tag mode public"
ok "a pushed tag is published; without a tag nothing is"

ready
echo v2.0.0 >"$tmp/state/latest"
run publish --push || die "older line"
[[ "$(cat "$tmp/state/latest")" == v2.0.0 ]] || die "took latest from a newer release"
ok "an older version does not become latest"

# --- the disk image by hand
ready
! FAKE_FAIL=edit run publish --push || die "edit"
echo image >"$tmp/mahcode-1.1.0-arm64.dmg"
gh release upload v1.1.0 "$tmp/mahcode-1.1.0-arm64.dmg"
run publish --push || die "rerun with a hand-added DMG"
grep -q 'arm64.dmg' "$tmp/state/1/assets/SHA256SUMS" || die "DMG lost"
ok "a DMG added to the draft by hand survives a rerun"

ready
run publish --push || die "publish"
echo image >"$tmp/mahcode-1.1.0-arm64.dmg"
run "$root/scripts/release-add-dmg.sh" "$tmp/mahcode-1.1.0-arm64.dmg" || die "add dmg"
run "$root/scripts/release-add-dmg.sh" "$tmp/mahcode-1.1.0-arm64.dmg" || die "add dmg twice"
(cd "$tmp/state/1/assets" && sha256sum -c --quiet SHA256SUMS) || die "sums after add"
[[ "$(grep -c 'arm64.dmg' "$tmp/state/1/assets/SHA256SUMS")" == 1 ]] || die "one DMG line"
ok "release-add-dmg.sh adds the file and one checksum line"

# --- the APK by hand. Fake build tools: the "APK" is a text file that says how it
# was signed and what it holds.
mkdir -p "$tmp/sdk/build-tools/37.0.0" "$tmp/nosdk" "$tmp/nohome"
cat >"$tmp/sdk/build-tools/37.0.0/apksigner" <<'FAKE'
#!/usr/bin/env bash
file="${!#}"
dn="$(sed -n 's/^dn=//p' "$file")"
[[ -n "$dn" ]] || { echo "DOES NOT VERIFY" >&2; exit 1; }
echo "Signer #1 certificate DN: $dn"
FAKE
cat >"$tmp/sdk/build-tools/37.0.0/aapt2" <<'FAKE'
#!/usr/bin/env bash
file="${!#}"
echo "package: name='$(sed -n 's/^id=//p' "$file")' versionCode='8' versionName='$(sed -n 's/^version=//p' "$file")' platformBuildVersionName='16'"
FAKE
chmod +x "$tmp/sdk/build-tools/37.0.0/"*
apk="$tmp/mahcode-1.1.0-android-arm64.apk"
fake_apk() { printf 'dn=%s\nid=%s\nversion=%s\n' "$1" "$2" "$3" >"$apk"; }
add_apk() { run env ANDROID_HOME="$tmp/sdk" "$root/scripts/release-add-file.sh" "$apk"; }
uploaded() { [[ -e "$tmp/state/1/assets/${apk##*/}" ]]; }
refused() {
    ! add_apk || die "accepted: $1"
    says "$2" || die "$1: wrong message"
    ! uploaded || die "uploaded: $1"
}

ready
run publish --push || die "publish"
fake_apk "" dev.mahcode.app 1.1.0
refused "an unsigned APK" "not properly signed"
fake_apk "C=US, O=Android, CN=Android Debug" dev.mahcode.app 1.1.0
refused "the Android debug key" "debug key"
fake_apk "CN=Rune Debug, O=Rune, C=US" dev.mahcode.app 1.1.0
refused "the debug key of rune" "debug key"
fake_apk "CN=mahcode" dev.mahcode.native 1.1.0
refused "the preview id" "not dev.mahcode.app"
fake_apk "CN=mahcode" dev.mahcode.app 1.0.0
refused "another version" "does not hold version 1.1.0"
ok "an unsigned, debug-signed, preview or wrong-version APK is refused"

fake_apk "CN=mahcode" dev.mahcode.app 1.1.0
# Only the fake gh and the system's own tools on PATH, and no SDK anywhere.
if ! PATH="$tmp/bin:/usr/bin:/bin" command -v apksigner aapt2 >/dev/null 2>&1; then
    ! run env PATH="$tmp/bin:/usr/bin:/bin" HOME="$tmp/nohome" ANDROID_HOME="$tmp/nosdk" ANDROID_SDK_ROOT= \
        "$root/scripts/release-add-file.sh" "$apk" || die "uploaded unchecked"
    says "cannot be checked" || die "no clear message without the tools"
    ! uploaded || die "uploaded without the tools"
    ok "without the Android build tools nothing is uploaded"
fi
add_apk || die "add apk"
add_apk || die "add apk twice"
uploaded || die "APK not uploaded"
(cd "$tmp/state/1/assets" && sha256sum -c --quiet SHA256SUMS) || die "sums after the APK"
[[ "$(grep -c 'android-arm64.apk' "$tmp/state/1/assets/SHA256SUMS")" == 1 ]] || die "one APK line"
ok "release-add-file.sh adds a signed APK and one checksum line"

echo junk >"$tmp/junk.apk"
! run "$root/scripts/release-add-file.sh" "$tmp/junk.apk" || die "any name accepted"
ok "only the release's names are accepted"

echo "All $passed release script tests passed."
