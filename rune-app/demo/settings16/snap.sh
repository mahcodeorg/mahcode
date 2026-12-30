#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/../.tmp/settings16"
mkdir -p "$OUT"
BIN="${RUNE_APP_BIN:-$ROOT/target/debug/mahcode-app}"

for sec in telegram speech devices server; do
  for theme in dark light; do
    "$BIN" --fixtures "$ROOT/demo/settings16" --settings-section "$sec" --rune-size 1200x800 --rune-theme "$theme" --rune-at 1.5 --prefer reduce-motion --rune-snap "$OUT/${sec}-${theme}-wide.png"
    "$BIN" --fixtures "$ROOT/demo/settings16" --settings-section "$sec" --rune-size 390x800 --rune-theme "$theme" --rune-at 1.5 --prefer reduce-motion --rune-snap "$OUT/${sec}-${theme}-390.png"
  done
done
