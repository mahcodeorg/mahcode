#!/usr/bin/env bash
set -euo pipefail

# Rebuild and reload every local mahcode piece in one go:
#   1. daemon + `mc` CLI   — release build, install, restart the service (launchd / systemd)
#   2. desktop app         — OS-aware: macOS app (darwin) or Linux WebKitGTK app (linux)
#   3. Android app         — auto-detected when an adb device is connected (or forced with --phone; skip with --no-phone)
#   4. Oracle cloud        — only with --cloud (daemon + relay)
#
# Usage: ./scripts/reload-all.sh [--cloud] [--phone] [--no-phone] [--no-daemon] [--no-app]
#   --cloud      also run ./scripts/cloud-deploy.sh all
#   --phone      force Android APK build/install (default: auto-detect connected adb device)
#   --no-phone   skip Android even if an adb device is connected
#   --no-daemon  skip rebuilding/restarting the daemon and mc
#   --no-app     skip the desktop app (macOS / Linux)
#
# Run it from your own terminal: restarting the daemon ends any agent session
# (Claude Code / Antigravity) that is hosted by it.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
# shellcheck source=scripts/local-env.sh
. "$ROOT/scripts/local-env.sh"
load_local_env "$ROOT"
BINARY_NAME="${BINARY_NAME:-${ALIAS_NAME:-mahcode}}"

DO_DAEMON=1 DO_APP=1 DO_CLOUD=0 DO_PHONE=auto
for arg in "$@"; do
    case "$arg" in
        --cloud) DO_CLOUD=1 ;;
        --phone) DO_PHONE=1 ;;
        --no-phone) DO_PHONE=0 ;;
        --no-daemon) DO_DAEMON=0 ;;
        --no-app) DO_APP=0 ;;
        -h|--help) sed -n '4,18p' "$0"; exit 0 ;;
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
    ./scripts/daemon.sh deploy "$BINARY_NAME"
    wait_healthy
    ok "${BINARY_NAME} → $(command -v "$BINARY_NAME" || echo 'not on PATH') ($("$BINARY_NAME" --version 2>/dev/null || echo '?'))"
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
            step "Linux app: build, install, relaunch"
            ./scripts/linux-app.sh --install --relaunch
            ok "mahcode-gui installed and relaunched"
            ;;
        *)
            step "Desktop app: skipped (unsupported OS '$HOST_OS')"
            ;;
    esac
fi

has_adb_device() {
    command -v adb >/dev/null 2>&1 && adb devices | awk 'NR>1 && $2=="device"' | grep -q .
}

if [[ $DO_PHONE == auto ]]; then
    if has_adb_device; then
        DO_PHONE=1
    else
        DO_PHONE=0
    fi
fi

if [[ $DO_PHONE == 1 ]]; then
    step "Android: build APK and install"
    if ! has_adb_device; then
        echo "    skipped: no adb device connected"
    else
        if [[ "$HOST_OS" == "Darwin" && -d "/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home" ]]; then
            export JAVA_HOME="${JAVA_HOME:-/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home}"
        fi
        (cd frontend && npm run build && npx cap sync android && cd android && ./gradlew assembleDebug)
        adb install -r frontend/android/app/build/outputs/apk/debug/app-debug.apk
        adb shell monkey -p dev.mahcode.app -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1 || true
        ok "APK installed and launched"
    fi
fi

if [[ $DO_CLOUD == 1 ]]; then
    step "Cloud: build image, deploy daemon + relay"
    ./scripts/cloud-deploy.sh all
    ok "cloud deployed"
fi

step "Done"
