#!/usr/bin/env bash
set -euo pipefail

# Build and install the thin native Linux WebKitGTK client (mahcode-gui).
#
# Usage: ./scripts/linux-app.sh [--skip-build] [--install] [--relaunch] [--test] [--chrome-desktop]
#   --skip-build      Reuse existing linux/target/release/mahcode-gui
#   --install         Install mahcode-gui, desktop icon, and Mahcode.desktop
#   --relaunch        Restart any running mahcode-gui instance (implies --install when used by reload-all)
#   --test            Run cargo test + clippy in linux/ and exit
#   --chrome-desktop  Also install a Mahcode-Chrome.desktop entry using an isolated Chrome profile

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LINUX_DIR="$PROJECT_ROOT/linux"
MANIFEST="$LINUX_DIR/Cargo.toml"

# shellcheck source=scripts/local-env.sh
. "$PROJECT_ROOT/scripts/local-env.sh"
load_local_env "$PROJECT_ROOT"

SKIP_BUILD=0
INSTALL=0
RELAUNCH=0
RUN_TESTS=0
CHROME_DESKTOP=0

for arg in "$@"; do
    case "$arg" in
        --skip-build) SKIP_BUILD=1 ;;
        --install) INSTALL=1 ;;
        --relaunch) RELAUNCH=1 ;;
        --test) RUN_TESTS=1 ;;
        --chrome-desktop) CHROME_DESKTOP=1 ;;
        -h|--help) sed -n '4,12p' "$0"; exit 0 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "error: the Linux WebKitGTK app can only be built on Linux" >&2
    exit 1
fi

command -v cargo >/dev/null 2>&1 || { echo "error: cargo not found" >&2; exit 1; }
command -v pkg-config >/dev/null 2>&1 || { echo "error: pkg-config not found" >&2; exit 1; }
pkg-config --exists webkit2gtk-4.1 gtk+-3.0 || {
    echo "error: missing webkit2gtk-4.1 or gtk+-3.0 development headers" >&2
    exit 1
}

if [[ "$RUN_TESTS" -eq 1 ]]; then
    echo "==> Checking and testing linux/ crate"
    cargo test --manifest-path "$MANIFEST"
    cargo clippy --manifest-path "$MANIFEST" -- -D warnings
    exit 0
fi

if [[ "$SKIP_BUILD" -eq 0 ]]; then
    echo "==> Building Linux WebKitGTK client (mahcode-gui)"
    cargo build --release --manifest-path "$MANIFEST"
fi

BIN_SRC="$LINUX_DIR/target/release/mahcode-gui"
[[ -x "$BIN_SRC" ]] || { echo "error: $BIN_SRC missing; run without --skip-build" >&2; exit 1; }

DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN_DIR="${MAHCODE_GUI_BIN_DIR:-$HOME/.local/bin}"
INSTALLED_BIN="$BIN_DIR/mahcode-gui"

install_icon() {
    local icon_dir="$DATA_HOME/icons/hicolor/256x256/apps"
    local icon_dst="$icon_dir/mahcode.png"
    local svg="$PROJECT_ROOT/macos/AppIcon.svg"
    mkdir -p "$icon_dir"
    if [[ ! -f "$svg" ]]; then
        return 0
    fi
    if [[ -f "$icon_dst" && ! "$svg" -nt "$icon_dst" ]]; then
        return 0
    fi
    local tmp_icon="$icon_dir/.mahcode.png.tmp.$$"
    if command -v rsvg-convert >/dev/null 2>&1; then
        if rsvg-convert -w 256 -h 256 "$svg" -o "$tmp_icon"; then
            mv -f "$tmp_icon" "$icon_dst"
        else
            rm -f "$tmp_icon"
        fi
    elif command -v magick >/dev/null 2>&1; then
        if magick -background none "$svg" -resize 256x256 "$tmp_icon"; then
            mv -f "$tmp_icon" "$icon_dst"
        else
            rm -f "$tmp_icon"
        fi
    fi
}

if [[ "$INSTALL" -eq 1 ]]; then
    mkdir -p "$BIN_DIR" "$DATA_HOME/applications"
    install -m 0755 "$BIN_SRC" "$INSTALLED_BIN"
    install_icon

    DESKTOP_FILE="$DATA_HOME/applications/Mahcode.desktop"
    cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Version=1.0
Name=Mahcode
Comment=mahcode desktop client (WebKitGTK)
Exec="$INSTALLED_BIN"
Terminal=false
Type=Application
Icon=mahcode
StartupNotify=true
StartupWMClass=dev.mahcode.app
EOF
    chmod 0755 "$DESKTOP_FILE"
    echo "==> Installed $INSTALLED_BIN and $DESKTOP_FILE"
fi

# The Chrome launcher does not need the WebKitGTK app installed.
if [[ "$CHROME_DESKTOP" -eq 1 ]]; then
    mkdir -p "$DATA_HOME/applications"
    install_icon
    CHROME_DESKTOP_FILE="$DATA_HOME/applications/Mahcode-Chrome.desktop"
    cat > "$CHROME_DESKTOP_FILE" <<EOF
[Desktop Entry]
Version=1.0
Name=Mahcode (Isolated Chrome)
Comment=mahcode web UI in an isolated Chrome profile
Exec=$PROJECT_ROOT/scripts/linux-chrome-app.sh
Terminal=false
Type=Application
Icon=mahcode
StartupNotify=true
StartupWMClass=mahcode-chrome
EOF
    chmod 0755 "$CHROME_DESKTOP_FILE"
    echo "==> Installed $CHROME_DESKTOP_FILE"
fi

if [[ "$INSTALL" -eq 1 || "$CHROME_DESKTOP" -eq 1 ]] && command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$DATA_HOME/applications" >/dev/null 2>&1 || true
fi

if [[ "$RELAUNCH" -eq 1 ]]; then
    TARGET_BIN="$BIN_SRC"
    [[ -x "$INSTALLED_BIN" ]] && TARGET_BIN="$INSTALLED_BIN"
    pkill -x mahcode-gui >/dev/null 2>&1 || true
    sleep 1
    if [[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]]; then
        nohup "$TARGET_BIN" >/dev/null 2>&1 &
        disown || true
        echo "==> Relaunched $TARGET_BIN"
    else
        echo "==> No GUI display detected; skipping relaunch"
    fi
fi
