#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FRONTEND_DIR="$ROOT_DIR/frontend"
TARGET="${1:-${VITE_DEV_PROXY_TARGET:-http://127.0.0.1:4040}}"

cd "$FRONTEND_DIR"

if [[ ! -d node_modules ]]; then
  echo "Installing frontend dependencies..."
  npm install
fi

echo "Starting mahcode web dev server..."
echo "  Frontend URL : http://localhost:5173"
echo "  Daemon proxy : $TARGET"
echo ""
echo "In the UI, click 'Add server' and enter: http://localhost:5173"
echo ""

VITE_DEV_PROXY_TARGET="$TARGET" exec npm run dev
