#!/usr/bin/env bash
set -euo pipefail

# Launch the mahcode Web UI in a Chromium-based browser with an isolated,
# extension-free profile so it never loads your main browsing session/extensions.
#
# Usage: ./scripts/linux-chrome-app.sh [URL]

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=scripts/local-env.sh
. "$PROJECT_ROOT/scripts/local-env.sh"
load_local_env "$PROJECT_ROOT"

if [[ -z "${MAHCODE_URL:-}" && -f "${XDG_CONFIG_HOME:-$HOME/.config}/mahcode/daemon.env" ]]; then
    # Read HOST/PORT defaults from daemon.env without overriding explicit env.
    while IFS= read -r line || [[ -n "$line" ]]; do
        line="${line%$'\r'}"
        # Trim leading whitespace and optional `export ` prefix.
        line="${line#"${line%%[![:space:]]*}"}"
        [[ -z "$line" || "$line" == \#* ]] && continue
        line="${line#export }"
        line="${line#"${line%%[![:space:]]*}"}"
        [[ "$line" == *=* ]] || continue
        k="${line%%=*}"
        v="${line#*=}"
        # Trim trailing whitespace on key and surrounding whitespace on value.
        k="${k%"${k##*[![:space:]]}"}"
        v="${v#"${v%%[![:space:]]*}"}"
        v="${v%"${v##*[![:space:]]}"}"
        if [[ "$v" == \"*\" ]]; then
            v="${v#\"}"
            v="${v%\"}"
        elif [[ "$v" == \'*\' ]]; then
            v="${v#\'}"
            v="${v%\'}"
        fi
        case "$k" in
            HOST) HOST="${HOST:-$v}" ;;
            PORT) PORT="${PORT:-$v}" ;;
        esac
    done < "${XDG_CONFIG_HOME:-$HOME/.config}/mahcode/daemon.env"
fi

HOST="${HOST:-127.0.0.1}"
case "$HOST" in
    0.0.0.0 | localhost) HOST="127.0.0.1" ;;
    :: | "[::]") HOST="[::1]" ;;
    \[*\]) ;;
    *:*) HOST="[$HOST]" ;;
esac
PORT="${PORT:-4040}"
TARGET_URL="${1:-${MAHCODE_URL:-http://${HOST}:${PORT}}}"

resolve_browser() {
    local candidate
    for candidate in google-chrome-stable google-chrome chromium chromium-browser brave brave-browser; do
        if command -v "$candidate" >/dev/null 2>&1; then
            command -v "$candidate"
            return 0
        fi
    done
    return 1
}

BROWSER_BIN="${MAHCODE_CHROME_BIN:-$(resolve_browser || true)}"
if [[ -z "$BROWSER_BIN" ]]; then
    echo "error: no Chrome/Chromium binary found (set MAHCODE_CHROME_BIN)" >&2
    exit 1
fi

DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
PROFILE_DIR="${MAHCODE_CHROME_PROFILE:-$DATA_HOME/mahcode/chrome-profile}"
mkdir -p "$PROFILE_DIR"

exec "$BROWSER_BIN" \
    --user-data-dir="$PROFILE_DIR" \
    --disable-extensions \
    --no-first-run \
    --no-default-browser-check \
    --disable-sync \
    --class=mahcode-chrome \
    --app="$TARGET_URL"
