#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FRONTEND_DIR="$ROOT_DIR/frontend"
TARGET="${1:-${VITE_DEV_PROXY_TARGET:-http://127.0.0.1:4040}}"
PORT="${WEB_DEV_PORT:-5173}"

cd "$FRONTEND_DIR"

if [[ ! -d node_modules ]]; then
  echo "Installing frontend dependencies..."
  npm install
fi

# Replace a dev server this script started earlier, so the page always shows
# the current source; refuse to start on a port something else holds.
listening_pids() {
  if command -v lsof > /dev/null 2>&1; then
    lsof -t -iTCP:"$PORT" -sTCP:LISTEN 2>/dev/null || true
  elif command -v ss > /dev/null 2>&1; then
    ss -ltnpH "sport = :$PORT" 2>/dev/null | grep -o 'pid=[0-9]*' | cut -d= -f2 | sort -u || true
  fi
}
process_cwd() {
  readlink "/proc/$1/cwd" 2>/dev/null || lsof -a -p "$1" -d cwd -Fn 2>/dev/null | sed -n 's/^n//p'
}
for pid in $(listening_pids); do
  if [[ "$(process_cwd "$pid")" == "$FRONTEND_DIR" ]]; then
    echo "Stopping the previous web dev server (pid $pid) on port $PORT..."
    kill "$pid"
    for _ in $(seq 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
  else
    echo "Port $PORT is used by another process (pid $pid). Set WEB_DEV_PORT to use a different port." >&2
    exit 1
  fi
done

echo "Starting mahcode web dev server..."
echo "  Frontend URL : http://localhost:$PORT"
echo "  Daemon proxy : $TARGET"
echo ""
echo "In the UI, click 'Add server' and enter: http://localhost:$PORT"
echo ""

# --force re-bundles dependencies instead of reusing a stale prebundle cache.
VITE_DEV_PROXY_TARGET="$TARGET" exec npm run dev -- --port "$PORT" --strictPort --force
