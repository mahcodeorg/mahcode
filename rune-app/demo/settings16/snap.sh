#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/../.tmp/settings16"
mkdir -p "$OUT"
BIN="${RUNE_APP_BIN:-$ROOT/target/debug/mahcode-app}"

if [ -n "${RUNE_URL:-}" ]; then
  SRC_ARGS=(--url "$RUNE_URL")
else
  SRC_ARGS=(--fixtures "$ROOT/demo/settings16")
fi

for sec in telegram speech devices server; do
  for theme in dark light; do
    "$BIN" "${SRC_ARGS[@]}" --settings-section "$sec" --rune-size 1200x800 --rune-theme "$theme" --rune-at 1.5 --prefer reduce-motion --rune-snap "$OUT/${sec}-${theme}-wide.png"
    "$BIN" "${SRC_ARGS[@]}" --settings-section "$sec" --rune-size 390x800 --rune-theme "$theme" --rune-at 1.5 --prefer reduce-motion --rune-snap "$OUT/${sec}-${theme}-390.png"
  done
done
