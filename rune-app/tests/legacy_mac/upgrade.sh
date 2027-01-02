#!/usr/bin/env bash
set -euo pipefail
[[ "${GITHUB_ACTIONS:-}" == true ]]
root="$(git rev-parse --show-toplevel)"
work="$root/.tmp/carry-over/mac"
app="$1"
old="$work/Old.app/Contents"
mkdir -p "$old/MacOS" "$work/state"
cp "$app/Contents/Info.plist" "$old/Info.plist"
plutil -replace CFBundleExecutable -string Old "$old/Info.plist"
clang -fobjc-arc -Wno-deprecated-declarations -framework AppKit -framework CoreGraphics -framework WebKit -framework Security \
    "$root/rune-app/tests/legacy_mac/seed.m" -o "$old/MacOS/Old"
codesign --force --sign - "$work/Old.app"
name="$(plutil -extract CFBundleExecutable raw "$app/Contents/Info.plist")"
binary="$app/Contents/MacOS/$name"
keychain="$work/fixture.keychain-db"
security create-keychain -p invented-ci-password "$keychain"
trap 'kill ${app_pid:-} ${server_pid:-} 2>/dev/null || true; security delete-keychain "$keychain"' EXIT
security set-keychain-settings "$keychain"
security default-keychain -s "$keychain"
security list-keychains -d user -s "$keychain"
security unlock-keychain -p invented-ci-password "$keychain"
"$old/MacOS/Old" "$binary"
python3 "$root/rune-app/tests/legacy_ios/fixture_server.py" "$work/authenticated" &
server_pid=$!
XDG_STATE_HOME="$work/state" "$binary" &
app_pid=$!
state="$work/state/mahcode-app/servers.json"
for attempt in {1..30}; do
    [[ ! -f "$work/authenticated" ]] || break
    kill -0 "$app_pid"
    sleep 1
done
python3 - "$state" <<'PY'
import json
import sys
from pathlib import Path
raw = Path(sys.argv[1]).read_text()
state = json.loads(raw)
assert [row["id"] for row in state["servers"]] == ["first", "fixture"]
assert state["selected"] == "fixture"
assert "invented-simulator-token" not in raw
PY
test -f "$work/authenticated"
