#!/usr/bin/env bash
set -euo pipefail

# Rebuild and reload every local mahcode piece in one go:
#   1. daemon + `mc` CLI   — release build, install, restart the service (launchd / systemd)
#   2. desktop app         — OS-aware: macOS app (darwin) or Linux Rune app (linux)
#   3. Android app         — auto-detected when an adb device is connected (or forced with --phone; skip with --no-phone)
#   4. Oracle cloud        — only with --cloud (daemon + relay)
#
# Usage: ./scripts/reload-all.sh [--cloud] [--phone] [--no-phone] [--no-daemon] [--no-app] [--no-clean]
#   --cloud      also run ./scripts/cloud-deploy.sh all
#   --phone      force Android APK build/install (default: auto-detect connected adb device)
#   --no-phone   skip Android even if an adb device is connected
#   --no-daemon  skip rebuilding/restarting the daemon and mc
#   --no-app     skip the desktop app (macOS / Linux)
#   --no-clean   keep build leftovers (by default, after a daemon deploy,
#                scripts/clean-build.sh removes target/debug, an oversized
#                target/release and old Docker build cache)
#
# Run it from your own terminal: restarting the daemon ends any agent session
# (Claude Code / Antigravity) that is hosted by it.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
# shellcheck source=scripts/local-env.sh
. "$ROOT/scripts/local-env.sh"
load_local_env "$ROOT"
BINARY_NAME="${BINARY_NAME:-${ALIAS_NAME:-mahcode}}"

DO_DAEMON=1 DO_APP=1 DO_CLOUD=0 DO_PHONE=auto DO_CLEAN=1
for arg in "$@"; do
    case "$arg" in
        --cloud) DO_CLOUD=1 ;;
        --phone) DO_PHONE=1 ;;
        --no-phone) DO_PHONE=0 ;;
        --no-daemon) DO_DAEMON=0 ;;
        --no-app) DO_APP=0 ;;
        --no-clean) DO_CLEAN=0 ;;
        -h|--help) sed -n '4,21p' "$0"; exit 0 ;;
        *) echo "error: unknown argument '$arg'" >&2; exit 2 ;;
    esac
done

PORT="${PORT:-4040}"
step() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
ok() { printf '\033[1;32m    ✓ %s\033[0m\n' "$*"; }

wait_healthy() {
    for _ in $(seq 1 60); do
        if curl -fsS "http://127.0.0.1:${PORT}/api/health" >/dev/null 2>&1; then
            ok "daemon healthy on :${PORT}"
            return 0
        fi
        sleep 1
    done
    echo "error: daemon did not become healthy within 60s (see: mahcode server status)" >&2
    return 1
}

if [[ $DO_DAEMON == 1 ]]; then
    step "Daemon + ${BINARY_NAME}: build, install, restart"
    # Nothing below uses target/debug, so skip that build.
    MAHCODE_SKIP_DEBUG_BUILD=1 ./scripts/daemon.sh deploy "$BINARY_NAME"
    wait_healthy
    ok "${BINARY_NAME} → $(command -v "$BINARY_NAME" || echo 'not on PATH') ($("$BINARY_NAME" --version 2>/dev/null || echo '?'))"
    if [[ $DO_CLEAN == 1 ]]; then
        step "Cleanup: build leftovers"
        ./scripts/clean-build.sh || true
    fi
fi

HOST_OS="$(uname -s)"

if [[ $DO_APP == 1 ]]; then
    case "$HOST_OS" in
        Darwin)
            step "macOS app: build, install, relaunch"
            ./scripts/macos-app.sh --install
            osascript -e 'tell application "mahcode" to quit' >/dev/null 2>&1 || true
            sleep 2
            open -a /Applications/mahcode.app
            ok "mahcode.app relaunched"
            ;;
        Linux)
            step "Linux Rune app (mahcode-app): build, install, relaunch"
            CARGO_NET_GIT_FETCH_WITH_CLI=true cargo build --release --manifest-path "$ROOT/rune-app/Cargo.toml" --bin mahcode-app
            BIN_DIR="${MAHCODE_GUI_BIN_DIR:-$HOME/.local/bin}"
            DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
            INSTALLED_BIN="$BIN_DIR/mahcode-app"
            mkdir -p "$BIN_DIR" "$DATA_HOME/applications"
            install -m 0755 "$ROOT/rune-app/target/release/mahcode-app" "$INSTALLED_BIN.new"
            mv -f "$INSTALLED_BIN.new" "$INSTALLED_BIN"
            DESKTOP_FILE="$DATA_HOME/applications/Mahcode.desktop"
            cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Version=1.0
Name=Mahcode
Comment=mahcode native desktop client (Rune)
Exec="$INSTALLED_BIN"
Terminal=false
Type=Application
Icon=mahcode
StartupNotify=true
StartupWMClass=dev.mahcode.native
EOF
            chmod 0755 "$DESKTOP_FILE"
            if command -v update-desktop-database >/dev/null 2>&1; then
                update-desktop-database "$DATA_HOME/applications" >/dev/null 2>&1 || true
            fi
            pkill -x mahcode-app >/dev/null 2>&1 || true
            pkill -x mahcode-gui >/dev/null 2>&1 || true
            sleep 0.5
            if [[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]]; then
                nohup "$INSTALLED_BIN" >/dev/null 2>&1 &
                disown || true
                ok "mahcode-app installed to $INSTALLED_BIN and relaunched"
            else
                ok "mahcode-app installed to $INSTALLED_BIN (no GUI display; skipped relaunch)"
            fi
            ;;
        *)
            step "Desktop app: skipped (unsupported OS '$HOST_OS')"
            ;;
    esac
fi

# adb: PATH first, then the SDK from ANDROID_HOME / ANDROID_SDK_ROOT,
# frontend/android/local.properties (sdk.dir) or the usual install locations.
find_adb() {
    if command -v adb >/dev/null 2>&1; then command -v adb; return 0; fi
    local sdk_dir=""
    if [[ -f frontend/android/local.properties ]]; then
        sdk_dir="$(sed -n 's/^sdk\.dir=//p' frontend/android/local.properties | tail -1)"
    fi
    local candidate
    for candidate in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$sdk_dir" \
        "$HOME/.local/share/android-sdk" "$HOME/Android/Sdk" "$HOME/Library/Android/sdk" \
        "/opt/homebrew/share/android-commandlinetools" "/opt/android-sdk"; do
        if [[ -n "$candidate" && -x "$candidate/platform-tools/adb" ]]; then
            echo "$candidate/platform-tools/adb"
            return 0
        fi
    done
    return 1
}

# JDK for Gradle: keep a working JAVA_HOME, else java on PATH, else the usual
# install locations (local JDK, Android Studio's bundled JBR, Homebrew, /usr/lib/jvm).
ensure_java_home() {
    if [[ -n "${JAVA_HOME:-}" && -x "$JAVA_HOME/bin/java" ]]; then return 0; fi
    unset JAVA_HOME
    if command -v java >/dev/null 2>&1; then return 0; fi
    local candidate
    for candidate in "$HOME/.local/share/jdk" "$HOME/.local/share/jdk"/*/ \
        /opt/android-studio/jbr "$HOME/.local/share/JetBrains/Toolbox/apps/android-studio/jbr" \
        "/Applications/Android Studio.app/Contents/jbr/Contents/Home" \
        /opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home /usr/lib/jvm/*/; do
        if [[ -x "${candidate%/}/bin/java" ]]; then
            export JAVA_HOME="${candidate%/}"
            return 0
        fi
    done
    return 1
}

ADB="$(find_adb || true)"

has_adb_device() {
    [[ -n "$ADB" ]] && "$ADB" devices | awk 'NR>1 && $2=="device"' | grep -q .
}

if [[ $DO_PHONE == auto ]]; then
    if has_adb_device; then
        DO_PHONE=1
    else
        DO_PHONE=0
        if [[ -z "$ADB" ]]; then
            step "Android: skipped (adb not found; set ANDROID_HOME or add platform-tools to PATH)"
        else
            step "Android: skipped (no authorized adb device; enable USB debugging and accept the prompt)"
        fi
    fi
fi

if [[ $DO_PHONE == 1 ]]; then
    step "Android: build APK and install"
    if ! has_adb_device; then
        echo "    skipped: no adb device connected"
    else
        if ! ensure_java_home; then
            echo "error: no JDK found for the Android build; set JAVA_HOME" >&2
            exit 1
        fi
        ok "adb: $ADB"
        ok "java: ${JAVA_HOME:-$(command -v java)}"
        APK=frontend/android/app/build/outputs/apk/debug/app-debug.apk
        rm -f "$APK"
        (cd frontend && npm run build && npx cap sync android && cd android && ./gradlew assembleDebug)
        if [[ ! -f "$APK" ]]; then
            echo "error: Gradle finished but $APK was not produced" >&2
            exit 1
        fi
        "$ADB" shell am force-stop dev.mahcode.app >/dev/null 2>&1 || true
        "$ADB" install -r "$APK"
        "$ADB" shell monkey -p dev.mahcode.app -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1 || true
        ok "APK installed and relaunched ($("$ADB" shell dumpsys package dev.mahcode.app | sed -n 's/.*lastUpdateTime=//p' | head -1))"
    fi
fi

if [[ $DO_CLOUD == 1 ]]; then
    step "Cloud: build image, deploy daemon + relay"
    ./scripts/cloud-deploy.sh all
    ok "cloud deployed"
fi

step "Done"
