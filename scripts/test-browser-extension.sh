#!/usr/bin/env bash
set -euo pipefail

# Run the node:test suites for the browser extension
# (crates/mahcode-browser/extension-tests; not shipped with the extension).
#
# Usage:
#   ./scripts/test-browser-extension.sh [node --test args...]
#
# Installs the test-only dependencies (jsdom) on first run, then runs every
# *.test.mjs. Needs Node.js >= 20.

cd "$(dirname "$0")/../crates/mahcode-browser/extension-tests"

if [ ! -d node_modules ]; then
  npm ci --no-audit --no-fund
fi

if [ "$#" -gt 0 ]; then
  exec node --test "$@"
fi
exec node --test ./*.test.mjs
