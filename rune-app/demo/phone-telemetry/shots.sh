#!/bin/sh
# Captures Rune app screenshots for phone overview sheet & telemetry (phone 390x844 + desktop 1280x800, dark + light).
# Usage: sh rune-app/demo/phone-telemetry/shots.sh [out-dir]
set -eu
OUT=$(cd "${1:-.tmp/phone-telemetry}" && pwd)
DIR=demo/phone-telemetry
F=$DIR/fixtures
APP=${MAHCODE_APP:-/Users/varg/Workspace/bash/mahcode/rune-app/target/debug/mahcode-app}
SID=${SESSION_ID:-s-demo}
if [ -n "${MAHCODE_URL:-}" ]; then
  SRC_FLAG="--url"
  SRC_VAL="$MAHCODE_URL"
else
  SRC_FLAG="--fixtures"
  SRC_VAL="$F"
fi

mkdir -p "$OUT/app-state/home"
export XDG_STATE_HOME="$OUT/app-state" HOME="$OUT/app-state/home"
cd rune-app

cat > "$OUT/open-phone-session.json" <<EOF
[
  { "type": "click", "key": "menu", "t": 0.3 },
  { "type": "click", "key": "sess-$SID", "t": 0.7 }
]
EOF
cat > "$OUT/open-desktop-session-telemetry.json" <<EOF
[
  { "type": "click", "key": "sess-$SID", "t": 0.3 },
  { "type": "click", "key": "telemetry-chip", "t": 0.7 }
]
EOF

for theme in dark light; do
  # Phone 390x844: bot chat, session, overview sheet open, telemetry sheet open
  $APP "$SRC_FLAG" "$SRC_VAL" --bot Gardener --rune-size 390x844 --rune-theme "$theme" --rune-at 1.5 --prefer reduce-motion --rune-snap "$OUT/app-phone-bot-$theme.png"
  $APP "$SRC_FLAG" "$SRC_VAL" --bot Gardener --rune-script "$OUT/open-phone-session.json" --rune-size 390x844 --rune-theme "$theme" --rune-at 2.5 --prefer reduce-motion --rune-snap "$OUT/app-phone-session-$theme.png"
  $APP "$SRC_FLAG" "$SRC_VAL" --bot Gardener --rune-script "$DIR/open-overview.json" --rune-size 390x844 --rune-theme "$theme" --rune-at 1.5 --prefer reduce-motion --rune-snap "$OUT/app-phone-overview-$theme.png"
  $APP "$SRC_FLAG" "$SRC_VAL" --bot Gardener --rune-script "$DIR/open-telemetry.json" --rune-size 390x844 --rune-theme "$theme" --rune-at 1.5 --prefer reduce-motion --rune-snap "$OUT/app-phone-telemetry-$theme.png"
  # Desktop 1280x800: telemetry popover for bot chat and session
  $APP "$SRC_FLAG" "$SRC_VAL" --bot Gardener --rune-script "$DIR/open-telemetry.json" --rune-size 1280x800 --rune-theme "$theme" --rune-at 1.5 --prefer reduce-motion --rune-snap "$OUT/app-desktop-telemetry-$theme.png"
  $APP "$SRC_FLAG" "$SRC_VAL" --bot Gardener --rune-script "$OUT/open-desktop-session-telemetry.json" --rune-size 1280x800 --rune-theme "$theme" --rune-at 2.5 --prefer reduce-motion --rune-snap "$OUT/app-desktop-session-telemetry-$theme.png"
done
