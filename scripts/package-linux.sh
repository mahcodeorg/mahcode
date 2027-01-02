#!/usr/bin/env bash
set -euo pipefail

# Linux packages from the release archives (nothing is compiled here).
#
# Usage:
#   ./scripts/package-linux.sh build --input DIR [--out DIR] [--arch LIST]
#   ./scripts/package-linux.sh aur   --input DIR [--out DIR]
#   ./scripts/package-linux.sh check-glibc FILE...
#
#   --input DIR  holds mahcode-<version>-<target>.tar.gz and
#                mahcode-gui-<version>-<target>.tar.gz (for `aur` also
#                SHA256SUMS; only that file is needed)
#   --out DIR    default: target/linux-packages
#   --arch LIST  "x86_64 aarch64" (default: both)
#   --version V  default: the VERSION file
#
# `build` writes a .deb and an .rpm per architecture and an Arch package for
# x86_64, with nfpm ($NFPM, else on PATH, else a pinned download).
# `aur` writes a ready AUR directory (PKGBUILD and the files it installs).
# `check-glibc` fails when a program needs a newer glibc than the packages declare.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SRC="$ROOT/packaging/linux"

NFPM_VERSION="2.49.2"
NFPM_SHA_x86_64="494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15"
NFPM_SHA_arm64="c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde"

# Oldest glibc the packages declare; a binary that needs more fails the build.
GLIBC_MIN="2.34"
# libstdc++ of GCC 11 (the speech engine is C++).
GCC_MIN="11"

# What the app loads when it starts, by distribution (rune-app/BUILDING.md). The program
# itself links none of them, so nothing would find them out. Without a GPU driver the app
# draws on the processor.
APP_DEB='"libwayland-client0", "libxkbcommon0", "libxkbcommon-x11-0", "libxcb1", "libx11-6", "libfontconfig1", "libvulkan1", "mesa-vulkan-drivers | vulkan-icd"'
APP_RPM='"libwayland-client", "libxkbcommon", "libxkbcommon-x11", "libxcb", "libX11", "fontconfig", "vulkan-loader", "mesa-vulkan-drivers"'
APP_ARCH='"wayland", "libxkbcommon", "libxkbcommon-x11", "libxcb", "libx11", "fontconfig", "vulkan-icd-loader"'

die() {
    echo "error: $*" >&2
    exit 1
}

usage() { sed -n '4,22p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; }

find_nfpm() {
    if [[ -n "${NFPM:-}" ]]; then
        return 0
    fi
    if command -v nfpm >/dev/null 2>&1; then
        NFPM=nfpm
        return 0
    fi
    local host sha asset
    case "$(uname -m)" in
        x86_64) host=x86_64 sha="$NFPM_SHA_x86_64" ;;
        aarch64 | arm64) host=arm64 sha="$NFPM_SHA_arm64" ;;
        *) die "no nfpm download for $(uname -m); set NFPM" ;;
    esac
    asset="nfpm_${NFPM_VERSION}_Linux_${host}.tar.gz"
    curl -fsSL "https://github.com/goreleaser/nfpm/releases/download/v${NFPM_VERSION}/$asset" \
        -o "$WORK/$asset" || die "could not download nfpm"
    echo "$sha  $WORK/$asset" | sha256sum -c --status || die "nfpm checksum mismatch"
    mkdir "$WORK/nfpm"
    tar -xzf "$WORK/$asset" -C "$WORK/nfpm" nfpm
    NFPM="$WORK/nfpm/nfpm"
}

check_glibc() {
    command -v readelf >/dev/null 2>&1 || return 0
    local need
    need="$(readelf -V -W "$1" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -n 1)"
    [[ -z "$need" || "$(printf '%s\n%s\n' "$need" "$GLIBC_MIN" | sort -V | tail -n 1)" == "$GLIBC_MIN" ]] ||
        die "$(basename "$1") needs glibc $need, the packages declare $GLIBC_MIN"
}

# nfpm configuration for one architecture; paths are relative to $WORK/<target>.
write_config() {
    local arch="$1" daemon="$2" app="$3"
    cat <<YAML
name: mahcode
arch: $arch
platform: linux
version: $VERSION
section: devel
priority: optional
maintainer: mahcodeorg <mahcodeorg@users.noreply.github.com>
description: Coding agent daemon, CLI and desktop app.
homepage: https://github.com/mahcodeorg/mahcode
license: MIT OR Apache-2.0
contents:
  # Owned, so that rpm removes them with the package.
  - {dst: /usr/lib/mahcode, type: dir}
  - {dst: /usr/share/doc/mahcode, type: dir}
  - {dst: /usr/share/licenses/mahcode, type: dir}
  - {src: $daemon/mahcode, dst: /usr/bin/mahcode, file_info: {mode: 0755}}
  - {src: $app/mahcode-gui, dst: /usr/bin/mahcode-gui, file_info: {mode: 0755}}
  - {src: $SRC/open-app, dst: /usr/lib/mahcode/open-app, file_info: {mode: 0755}}
  - {src: marker-deb, dst: /usr/lib/mahcode/package, packager: deb, file_info: {mode: 0644}}
  - {src: marker-rpm, dst: /usr/lib/mahcode/package, packager: rpm, file_info: {mode: 0644}}
  - {src: marker-arch, dst: /usr/lib/mahcode/package, packager: archlinux, file_info: {mode: 0644}}
  - {src: $SRC/mahcode.service, dst: /usr/lib/systemd/user/mahcode.service, file_info: {mode: 0644}}
  - {src: $SRC/Mahcode.desktop, dst: /usr/share/applications/Mahcode.desktop, file_info: {mode: 0644}}
  - {src: $app/mahcode.png, dst: /usr/share/icons/hicolor/256x256/apps/mahcode.png, file_info: {mode: 0644}}
  - {src: $daemon/README.md, dst: /usr/share/doc/mahcode/README.md, file_info: {mode: 0644}}
  - {src: $daemon/LICENSE-MIT, dst: /usr/share/licenses/mahcode/LICENSE-MIT, file_info: {mode: 0644}}
  - {src: $daemon/LICENSE-APACHE, dst: /usr/share/licenses/mahcode/LICENSE-APACHE, file_info: {mode: 0644}}
scripts:
  postinstall: $SRC/postinstall.sh
  postremove: $SRC/postremove.sh
overrides:
  # The app's libraries are only recommended: apt and dnf install them by default,
  # and a server leaves them out with --no-install-recommends / weak_deps=False.
  deb:
    depends: ["libc6 (>= $GLIBC_MIN)", "libstdc++6 (>= $GCC_MIN)", "libgcc-s1"]
    recommends: [$APP_DEB, "git", "xdg-utils", "libnotify-bin"]
  rpm:
    depends: ["glibc >= $GLIBC_MIN", "libstdc++ >= $GCC_MIN", "libgcc"]
    recommends: [$APP_RPM, "git", "xdg-utils", "libnotify"]
  # pacman installs no optional dependencies by itself, so the app's libraries
  # are required here.
  archlinux:
    depends: ["glibc>=$GLIBC_MIN", "gcc-libs", $APP_ARCH]
archlinux:
  scripts:
    postupgrade: $SRC/postinstall.sh
YAML
}

build() {
    local arch target deb_arch daemon app stage
    find_nfpm
    for arch in $ARCHS; do
        case "$arch" in
            x86_64) deb_arch=amd64 ;;
            aarch64) deb_arch=arm64 ;;
            *) die "unknown architecture $arch" ;;
        esac
        target="$arch-unknown-linux-gnu"
        daemon="mahcode-$VERSION-$target"
        app="mahcode-gui-$VERSION-$target"
        stage="$WORK/$target"
        mkdir "$stage"
        tar -xzf "$INPUT/$daemon.tar.gz" -C "$stage"
        tar -xzf "$INPUT/$app.tar.gz" -C "$stage"
        check_glibc "$stage/$daemon/mahcode"
        check_glibc "$stage/$app/mahcode-gui"
        echo deb >"$stage/marker-deb"
        echo rpm >"$stage/marker-rpm"
        echo arch >"$stage/marker-arch"
        write_config "$deb_arch" "$daemon" "$app" >"$stage/nfpm.yaml"
        (
            cd "$stage"
            "$NFPM" package -f nfpm.yaml -p deb -t "$OUT/mahcode_${VERSION}_${deb_arch}.deb"
            "$NFPM" package -f nfpm.yaml -p rpm -t "$OUT/mahcode-${VERSION}-1.${arch}.rpm"
            if [[ "$arch" == x86_64 ]]; then
                "$NFPM" package -f nfpm.yaml -p archlinux -t "$OUT/mahcode-${VERSION}-1-${arch}.pkg.tar.zst"
            fi
        )
    done
}

aur() {
    local sums="$INPUT/SHA256SUMS" asset sha list=""
    [[ -f "$sums" ]] || die "$sums not found"
    for asset in "mahcode-$VERSION-x86_64-unknown-linux-gnu.tar.gz" \
        "mahcode-gui-$VERSION-x86_64-unknown-linux-gnu.tar.gz"; do
        sha="$(awk -v f="$asset" '$2 == f { print $1; exit }' "$sums")"
        [[ -n "$sha" ]] || die "no checksum for $asset in $sums"
        list+="'$sha' "
    done
    for asset in mahcode.service Mahcode.desktop open-app; do
        cp "$SRC/$asset" "$OUT/$asset"
        list+="'$(sha256sum "$OUT/$asset" | awk '{ print $1 }')' "
    done
    sed -e "s/@VERSION@/$VERSION/" -e "s/@SHA256SUMS@/${list% }/" "$SRC/PKGBUILD.in" >"$OUT/PKGBUILD"
    {
        echo 'post_install() {'
        sed '1d' "$SRC/postinstall.sh"
        echo '}'
        echo 'post_upgrade() {'
        sed '1d' "$SRC/postinstall.sh"
        echo '}'
        echo 'post_remove() {'
        sed '1d' "$SRC/postremove.sh"
        echo '}'
    } >"$OUT/mahcode.install"
    # The AUR also wants .SRCINFO, which only makepkg can write.
    if command -v makepkg >/dev/null 2>&1; then
        (cd "$OUT" && makepkg --printsrcinfo >.SRCINFO)
    else
        echo "note: run 'makepkg --printsrcinfo >.SRCINFO' in $OUT before publishing" >&2
    fi
}

main() {
    local command="${1:-}"
    case "$command" in
        build | aur) shift ;;
        check-glibc)
            shift
            [[ $# -gt 0 ]] || die "check-glibc needs a file"
            command -v readelf >/dev/null 2>&1 || die "check-glibc needs readelf (binutils)"
            local file
            for file in "$@"; do check_glibc "$file"; done
            return 0
            ;;
        -h | --help) usage; return 0 ;;
        *) usage >&2; return 2 ;;
    esac
    INPUT="" OUT="$ROOT/target/linux-packages" ARCHS="x86_64 aarch64" VERSION=""
    while [[ $# -gt 0 ]]; do
        [[ $# -ge 2 ]] || die "missing value for $1"
        case "$1" in
            --input) INPUT="$2" ;;
            --out) OUT="$2" ;;
            --arch) ARCHS="$2" ;;
            --version) VERSION="$2" ;;
            *) die "unknown option $1" ;;
        esac
        shift 2
    done
    [[ -d "$INPUT" ]] || die "--input DIR is required"
    INPUT="$(cd "$INPUT" && pwd)"
    VERSION="${VERSION:-$(tr -d '[:space:]' <"$ROOT/VERSION")}"
    mkdir -p "$OUT"
    OUT="$(cd "$OUT" && pwd)"
    # Beside the output, not in a shared temporary folder.
    WORK="$(mktemp -d "$OUT/.work.XXXXXX")"
    trap 'rm -rf "$WORK"' EXIT
    "$command"
}

main "$@"
