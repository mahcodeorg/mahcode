#!/usr/bin/env bash
# Test one Linux package in a throwaway container: install an older package,
# upgrade to the new one, run it, and remove it with the user's data kept.
# Run as root inside a container only (release.yml):
#
#   docker run --rm -v "$PWD:/src:ro" debian:12 \
#     bash /src/scripts/test-linux-package.sh <new package> <older package> <version>
#
# There is no systemd in a container: the user unit is not started here.
set -euo pipefail

[[ -f /.dockerenv || -f /run/.containerenv ]] ||
    { echo "error: this installs and removes packages; run it in a throwaway container" >&2; exit 1; }
[[ $# -eq 3 ]] || { echo "usage: $0 <new package> <older package> <version>" >&2; exit 2; }
new="$1"
old="$2"
version="$3"
src="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

case "$new" in
*.deb)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q
    apt-get install -y -q curl ca-certificates
    install_package() { apt-get install -y -q "$1"; }
    remove_package() { apt-get remove -y -q mahcode; }
    installed() { dpkg-query -W -f='${Version}' mahcode; }
    command_hint="sudo apt install"
    ;;
*.rpm)
    dnf install -y -q util-linux # runuser
    install_package() { dnf install -y -q "$1"; }
    remove_package() { dnf remove -y -q mahcode; }
    installed() { rpm -q --qf '%{VERSION}' mahcode; }
    command_hint="sudo dnf install"
    ;;
*.pkg.tar.zst)
    pacman -Syu --noconfirm --noprogressbar >/dev/null
    install_package() { pacman -U --noconfirm --noprogressbar "$1"; }
    remove_package() { pacman -R --noconfirm mahcode; }
    installed() { pacman -Q mahcode | sed -E 's/^mahcode (.*)-[0-9]+$/\1/'; }
    command_hint="sudo pacman -U"
    ;;
*)
    echo "error: unknown package type: $new" >&2
    exit 2
    ;;
esac

ok() { echo "ok: $1"; }
die() {
    echo "FAILED: $1" >&2
    exit 1
}

useradd -m tester
home=/home/tester
mkdir -p "$home/work/scripts"
cp "$src/scripts/smoke-server.sh" "$home/work/scripts/"
chown -R tester "$home/work"
as_user() { runuser -u tester -- env HOME="$home" "$@"; }
# The data folder stays between runs, to see that it survives.
serve_check() { as_user env SMOKE_DIR="$home/state" bash "$home/work/scripts/smoke-server.sh" /usr/bin/mahcode "$version"; }

install_package "$old"
[[ "$(installed)" == 0.0.1 ]] || die "the older package is not installed: $(installed)"
serve_check
[[ -f "$home/state/data/mahcode.db" ]] || die "no data was written"
ok "older package installed and serving"

install_package "$new"
[[ "$(installed)" == "$version" ]] || die "not upgraded: $(installed)"
serve_check
ok "upgraded to $version, serving the same data"

for file in /usr/bin/mahcode-gui /usr/lib/mahcode/open-app /usr/lib/mahcode/package \
    /usr/lib/systemd/user/mahcode.service /usr/share/applications/Mahcode.desktop \
    /usr/share/icons/hicolor/256x256/apps/mahcode.png; do
    [[ -e "$file" ]] || die "missing $file"
done
said="$(as_user /usr/bin/mahcode-gui --version)" || die "the desktop app does not start"
[[ "$said" == "mahcode $version" || "$new" == *"0.0.1"* ]] || die "the desktop app says: $said"
! ldd /usr/bin/mahcode-gui | grep -F 'not found' || die "the desktop app misses libraries"
# It loads the window and graphics libraries only when it starts, so ldd cannot
# tell whether the declared packages bring them.
libraries="$(ldconfig -p)"
for name in libwayland-client.so.0 libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb.so.1 \
    libX11.so.6 libfontconfig.so.1 libvulkan.so.1; do
    grep -qF "$name " <<<"$libraries" || die "the package did not bring $name"
done
ok "desktop app, its files and libraries"

before="$(sha256sum /usr/bin/mahcode)"
if said="$(as_user /usr/bin/mahcode update --yes 2>&1)"; then
    die "mahcode update did not refuse: $said"
fi
echo "$said"
[[ "$said" == *"package manager"* && "$said" == *"$command_hint"* ]] ||
    die "mahcode update does not point to the package manager"
[[ "$(sha256sum /usr/bin/mahcode)" == "$before" ]] || die "mahcode update changed the program"
ok "mahcode update leaves the package alone"

remove_package
[[ ! -e /usr/bin/mahcode && ! -e /usr/bin/mahcode-gui && ! -e /usr/lib/mahcode &&
    ! -e /usr/share/applications/Mahcode.desktop &&
    ! -e /usr/share/icons/hicolor/256x256/apps/mahcode.png ]] ||
    die "files are left after removal"
[[ -f "$home/state/data/mahcode.db" ]] || die "the user's data was removed"
ok "removed; the user's data is kept"
