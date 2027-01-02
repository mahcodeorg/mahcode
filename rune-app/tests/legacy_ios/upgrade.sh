#!/usr/bin/env bash
# Run only on an isolated Apple Silicon GitHub runner. The fixture uses the final bundle ID.
set -euo pipefail
[[ "${GITHUB_ACTIONS:-}" == true ]]
root="$(git rev-parse --show-toplevel)"
fixture="$root/rune-app/tests/legacy_ios"
work="$root/.tmp/carry-over/ios"
mkdir -p "$work/Old.app"
app="$1"

device="$(xcrun simctl list devices available -j | python3 -c '
import json, sys
devices = json.load(sys.stdin)["devices"]
for runtime in reversed(sorted(devices)):
    for device in devices[runtime]:
        if device["name"].startswith("iPhone"):
            print(device["udid"])
            raise SystemExit
raise SystemExit("No iPhone simulator is available")
')"
xcrun simctl boot "$device"
xcrun simctl bootstatus "$device" -b

old="$work/Old.app"
cat >"$old/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Old</string>
<key>CFBundleIdentifier</key><string>dev.mahcode.app</string>
<key>CFBundleName</key><string>Migration Fixture</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>1.0</string>
<key>CFBundleSupportedPlatforms</key><array><string>iPhoneSimulator</string></array>
<key>MinimumOSVersion</key><string>15.0</string>
<key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
</dict></plist>
PLIST
xcrun --sdk iphonesimulator clang -target arm64-apple-ios15.0-simulator -fobjc-arc \
    -framework UIKit -framework CoreGraphics -framework WebKit -framework Security "$fixture/seed.m" -o "$old/Old"
# Use the same invented access group across the simulator upgrade.
entitlements="$work/fixture-entitlements.plist"
cat > "$entitlements" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>application-identifier</key><string>CI00000001.dev.mahcode.app</string>
<key>keychain-access-groups</key><array><string>CI00000001.dev.mahcode.app</string></array>
</dict></plist>
PLIST
codesign --force --sign - --entitlements "$entitlements" "$old"
codesign --force --sign - --entitlements "$entitlements" "$app"
xcrun simctl install "$device" "$old"
xcrun simctl launch "$device" dev.mahcode.app
data="$(xcrun simctl get_app_container "$device" dev.mahcode.app data)"
wait_file() {
    for attempt in {1..30}; do
        [[ ! -f "$1" ]] || return 0
        sleep 1
    done
    echo "Timed out waiting for $2" >&2
    return 1
}
wait_file "$data/Documents/legacy-seeded" "the legacy WebView fixture"
# WebKit commits localStorage in the network process after the JavaScript callback.
sleep 3
xcrun simctl terminate "$device" dev.mahcode.app
xcrun simctl install "$device" "$app"
python3 "$fixture/fixture_server.py" "$work/authenticated" &
server_pid=$!
trap 'kill "$server_pid" 2>/dev/null || true' EXIT
xcrun simctl launch "$device" dev.mahcode.app
data="$(xcrun simctl get_app_container "$device" dev.mahcode.app data)"
state="$data/Library/Application Support/mahcode-app/servers.json"
wait_file "$state" "the imported server list"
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
wait_file "$work/authenticated" "the daemon request using the imported token"
cp "$state" "$work/first-start.json"
xcrun simctl terminate "$device" dev.mahcode.app
rm "$work/authenticated"
xcrun simctl launch "$device" dev.mahcode.app
wait_file "$work/authenticated" "the authenticated request on second launch"
cmp "$work/first-start.json" "$state"
