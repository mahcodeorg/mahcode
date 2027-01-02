#!/usr/bin/env bash
set -euo pipefail
[[ "${GITHUB_ACTIONS:-}" == true ]]
root="$(git rev-parse --show-toplevel)"
work="$root/.tmp/carry-over/emulator"
mkdir -p "$work/classes" "$work/dex"
tools="$ANDROID_HOME/build-tools/36.0.0"
platform="$ANDROID_HOME/platforms/android-36/android.jar"
cat > "$work/AndroidManifest.xml" <<'XML'
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="dev.mahcode.app" android:versionCode="1">
    <uses-sdk android:minSdkVersion="26" android:targetSdkVersion="35"/>
    <application android:debuggable="true" android:label="Old fixture">
        <activity android:name="dev.mahcode.fixture.Seed" android:exported="true"/>
    </application>
</manifest>
XML
javac -source 8 -target 8 -classpath "$platform" -d "$work/classes" "$root/rune-app/tests/legacy_android/Seed.java"
"$tools/d8" --lib "$platform" --output "$work/dex" $(find "$work/classes" -name '*.class')
"$tools/aapt2" link -I "$platform" --manifest "$work/AndroidManifest.xml" -o "$work/old-raw.apk"
(cd "$work/dex" && zip -q "$work/old-raw.apk" classes.dex)
"$tools/zipalign" -f 4 "$work/old-raw.apk" "$work/old-aligned.apk"
"$tools/apksigner" sign --ks "$RUNE_ANDROID_KEYSTORE" --ks-key-alias "$RUNE_ANDROID_KEY_ALIAS" \
    --ks-pass env:RUNE_ANDROID_STORE_PASS --key-pass env:RUNE_ANDROID_KEY_PASS \
    --out "$work/old.apk" "$work/old-aligned.apk"

app=dev.mahcode.app
state=files/mahcode-app/servers.json
launcher="$app/dev.mahcode.migration.LegacyActivity"
adb install -r "$work/old.apk"
adb shell am start -W -n "$app/dev.mahcode.fixture.Seed"
for attempt in {1..30}; do
    if adb shell run-as "$app" test -f files/legacy-ready; then break; fi
    sleep 1
done
adb shell run-as "$app" test -f files/legacy-ready
sleep 3
adb install -r "$1"
python3 "$root/rune-app/tests/legacy_ios/fixture_server.py" "$work/authenticated" &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
adb reverse tcp:4141 tcp:4141
adb shell am start -W -n "$launcher" -a android.intent.action.MAIN -c android.intent.category.LAUNCHER
for attempt in {1..30}; do
    [[ ! -f "$work/authenticated" ]] || break
    sleep 1
done
test -f "$work/authenticated"
adb shell run-as "$app" cat "$state" > "$work/first.json"
python3 - "$work/first.json" <<'PY'
import json
import sys
from pathlib import Path
raw = Path(sys.argv[1]).read_text()
state = json.loads(raw)
assert [row["id"] for row in state["servers"]] == ["first", "fixture"]
assert state["selected"] == "fixture"
assert "invented-simulator-token" not in raw
PY

pair='mahcode://pair?fixture=1'
assert_pairing_is_open() {
    for attempt in {1..10}; do
        adb shell rm -f /data/local/tmp/carry-window.xml
        adb shell uiautomator dump /data/local/tmp/carry-window.xml >/dev/null 2>&1 || continue
        xml="$(adb exec-out cat /data/local/tmp/carry-window.xml 2>/dev/null)" || continue
        if grep -Eiq 'pairing link|pair with a computer|pairing code' <<< "$xml"; then
            return 0
        fi
        sleep 1
    done
    echo "Pairing did not open" >&2
    return 1
}

resumed_rune_activity() {
    for attempt in {1..20}; do
        activities="$(adb shell dumpsys activity activities)"
        record="$(sed -nE '/(topResumedActivity|mResumedActivity).*dev\.rune\.RuneActivity/s/.*ActivityRecord\{([^ ]+).*/\1/p' <<< "$activities" | head -n 1)"
        if [[ -n "$record" ]]; then
            printf '%s\n' "$record"
            return 0
        fi
        sleep 1
    done
    echo "RuneActivity did not resume" >&2
    return 1
}

adb shell am force-stop "$app"
adb shell am start -W -a android.intent.action.VIEW -d "$pair" "$app"
assert_pairing_is_open
adb shell run-as "$app" cat "$state" > "$work/second.json"
cmp "$work/first.json" "$work/second.json"
echo "Verified second cold launch and cold pairing link"
pid="$(adb shell pidof "$app")"
activity="$(resumed_rune_activity)"
adb shell input keyevent KEYCODE_BACK
adb shell am start -W -a android.intent.action.VIEW -d 'mahcode://pair?fixture=2' "$app"
assert_pairing_is_open
test "$(resumed_rune_activity)" = "$activity"
echo "Verified warm pairing link"
adb shell input keyevent KEYCODE_HOME
adb shell am start -W -n "$launcher" -a android.intent.action.MAIN -c android.intent.category.LAUNCHER
test "$(resumed_rune_activity)" = "$activity"
test "$(adb shell pidof "$app")" = "$pid"
echo "Verified launcher resumed the same Rune activity and process"
