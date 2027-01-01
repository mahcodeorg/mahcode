#!/usr/bin/env bash
set -euo pipefail

# Build the native app (rune-app/) for one platform. Nothing is uploaded or published, unless
# notarization credentials are in the environment (then `macos` sends the build to Apple).
# See rune-app/BUILDING.md.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_DIR="$ROOT/rune-app"
MANIFEST="$APP_DIR/Cargo.toml"
APP_ID_RS="$APP_DIR/src/model/app_id.rs"
ICON_SVG="$ROOT/macos/AppIcon.svg"
# shellcheck source=scripts/macos-profile.sh
source "$ROOT/scripts/macos-profile.sh"

# The tool set the app is built with.
RUST_VERSION="1.100.1"
NDK_VERSION="29.0.14206865"
BUILD_TOOLS_VERSION="37.0.0"
ANDROID_PLATFORM="36"
JDK_MAJOR="21"
KOTLIN_VERSION="2.4.0"
MIN_MACOS="13.0"
MIN_IOS="15.0"

usage() {
    cat <<'USAGE'
Usage: scripts/rune-app-build.sh <platform> [--preview|--final] [--release] [--no-sign] [--out <dir>]

Platforms:
  macos     .app and .zip (a notarized .dmg with notarization credentials)
  ios-sim   .app for the iOS Simulator and a zip of it
  ios       signed .ipa for a real device, ready for App Store Connect
  android   arm64-v8a .apk
  identity  only print id, name, version and build number

Options:
  --preview   "mahcode Native", dev.mahcode.native (default): installs beside the current apps
  --final     "mahcode", dev.mahcode.app: takes the place of the current apps
  --release   optimised build (default: debug)
  --no-sign   ios only: an unsigned .app, no signing variables needed. It cannot be installed.
  --out <dir> output folder (default: <cargo target dir>/rune-app)

Signing comes only from the environment (never from arguments or files):
  macos    APPLE_SIGN_IDENTITY (default: ad-hoc), APPLE_NOTARY_PROFILE or
           APPLE_NOTARY_KEY + APPLE_NOTARY_KEY_ID + APPLE_NOTARY_ISSUER_ID,
           APPLE_MACOS_PROVISIONING_PROFILE (path, needs APPLE_SIGN_IDENTITY): push
           notifications; without it the app has none
  ios      APPLE_SIGN_IDENTITY and APPLE_PROVISIONING_PROFILE (path), both required
           unless --no-sign
  android  RUNE_ANDROID_KEYSTORE, RUNE_ANDROID_STORE_PASS, RUNE_ANDROID_KEY_ALIAS,
           RUNE_ANDROID_KEY_PASS (default: the debug key)
USAGE
}

die() {
    echo "rune-app-build: $*" >&2
    exit 1
}

# ---- arguments ------------------------------------------------------------------------------

PLATFORM=""
CHANNEL="preview"
CHANNEL_SET=0
PROFILE="debug"
NO_SIGN=0
OUT=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        macos | ios-sim | ios | android | identity)
            [[ -z "$PLATFORM" ]] || die "one platform per run"
            PLATFORM="$1"
            ;;
        # `linux` and `windows` belong here once their builds are added.
        --preview | --final)
            [[ "$CHANNEL_SET" -eq 0 || "--$CHANNEL" == "$1" ]] || die "--preview and --final exclude each other"
            CHANNEL="${1#--}"
            CHANNEL_SET=1
            ;;
        --release) PROFILE="release" ;;
        --no-sign) NO_SIGN=1 ;;
        --out)
            [[ $# -ge 2 && -n "$2" ]] || die "--out needs a folder"
            OUT="$2"
            shift
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            usage >&2
            die "unknown argument '$1'"
            ;;
    esac
    shift
done
[[ -n "$PLATFORM" ]] || { usage >&2; exit 2; }
[[ "$NO_SIGN" -eq 0 || "$PLATFORM" == "ios" ]] || die "--no-sign is for 'ios' only"

# ---- identity and version -------------------------------------------------------------------

rust_const() {
    local value
    value="$(sed -nE "s/^pub const $1: &str = \"([^\"]*)\";.*/\1/p" "$APP_ID_RS")"
    [[ -n "$value" ]] || die "$1 not found in ${APP_ID_RS#"$ROOT/"}"
    printf '%s' "$value"
}

if [[ "$CHANNEL" == "final" ]]; then
    APP_ID="$(rust_const FINAL_APP_ID)"
    APP_NAME="$(rust_const DEV_DISPLAY_NAME)"
else
    APP_ID="$(rust_const PREVIEW_APP_ID)"
    APP_NAME="$(rust_const PREVIEW_DISPLAY_NAME)"
fi
VERSION="$(tr -d '[:space:]' <"$ROOT/VERSION")"
BUILD_NUMBER="$(tr -d '[:space:]' <"$ROOT/BUILD_NUMBER")"

if [[ "$PLATFORM" == "identity" ]]; then
    printf 'id=%s\nname=%s\nversion=%s\nbuild=%s\n' "$APP_ID" "$APP_NAME" "$VERSION" "$BUILD_NUMBER"
    exit 0
fi

if [[ "$CHANNEL" == "final" ]]; then
    cat >&2 <<WARNING

  !!  WARNING: FINAL identity: "$APP_NAME" ($APP_ID)
  !!  This build REPLACES the current mahcode app wherever it is installed or uploaded.
  !!  Do not hand it out or install it before the switch has been decided.

WARNING
fi

if [[ "$PLATFORM" == "ios" && "$NO_SIGN" -eq 0 ]]; then
    [[ -n "${APPLE_SIGN_IDENTITY:-}" && -n "${APPLE_PROVISIONING_PROFILE:-}" ]] ||
        die "a device build needs APPLE_SIGN_IDENTITY and APPLE_PROVISIONING_PROFILE in the environment. Use 'ios-sim' for the Simulator, or --no-sign."
    [[ -f "$APPLE_PROVISIONING_PROFILE" ]] || die "APPLE_PROVISIONING_PROFILE does not name a file"
fi
MAC_PROFILE=""
if [[ "$PLATFORM" == "macos" && -n "${APPLE_MACOS_PROVISIONING_PROFILE:-}" ]]; then
    MAC_PROFILE="$APPLE_MACOS_PROVISIONING_PROFILE"
    [[ -f "$MAC_PROFILE" ]] || die "APPLE_MACOS_PROVISIONING_PROFILE does not name a file"
    identity="${APPLE_SIGN_IDENTITY:-${RUNE_BUNDLE_SIGN_IDENTITY:-}}"
    [[ -n "$identity" && "$identity" != "-" ]] ||
        die "APPLE_MACOS_PROVISIONING_PROFILE needs APPLE_SIGN_IDENTITY"
    require_push_profile "$MAC_PROFILE" "$APP_ID" ||
        die "the macOS provisioning profile cannot be used for push notifications"
fi

# ---- tools ----------------------------------------------------------------------------------

export CARGO_NET_GIT_FETCH_WITH_CLI=true
# A rustup toolchain of the pinned version wins over whatever is first on PATH.
for dir in "${RUSTUP_HOME:-$HOME/.rustup}/toolchains/$RUST_VERSION"-*/bin; do
    if [[ -x "$dir/rustc" ]]; then
        export PATH="$dir:$PATH"
        break
    fi
done
export PATH="$PATH:${CARGO_HOME:-$HOME/.cargo}/bin"
export RUSTUP_TOOLCHAIN="$RUST_VERSION"

MISSING=()
need() { command -v "$1" >/dev/null 2>&1 || MISSING+=("$1: $2"); }
need_target() {
    local sysroot
    sysroot="$(rustc --print sysroot 2>/dev/null || true)"
    [[ -d "$sysroot/lib/rustlib/$1/lib" ]] ||
        MISSING+=("Rust target $1: rustup target add --toolchain $RUST_VERSION $1")
}
stop_if_missing() {
    [[ ${#MISSING[@]} -eq 0 ]] && return 0
    echo "rune-app-build: missing for '$PLATFORM':" >&2
    printf '  - %s\n' "${MISSING[@]}" >&2
    exit 1
}

REV="$(sed -nE 's/^rune = \{.*rev = "([0-9a-f]{40})".*/\1/p' "$MANIFEST" | head -n 1)"
[[ -n "$REV" ]] || die "no Rune revision in rune-app/Cargo.toml"
INSTALL_CLI="cargo install --locked --git https://github.com/anomalyco/rune --rev $REV rune-cli"

[[ "$(rustc --version 2>/dev/null)" == "rustc $RUST_VERSION "* ]] ||
    MISSING+=("Rust $RUST_VERSION: rustup toolchain install $RUST_VERSION")
need cargo "install Rust with rustup"
need python3 "install Python 3"
if [[ ! -f "$ICON_SVG" ]]; then MISSING+=("macos/AppIcon.svg"); fi
if command -v rsvg-convert >/dev/null 2>&1; then
    RASTER="rsvg"
elif command -v magick >/dev/null 2>&1; then
    RASTER="magick"
elif command -v sips >/dev/null 2>&1; then
    RASTER="sips"
else
    MISSING+=("an SVG rasteriser: rsvg-convert, magick or sips")
fi
if [[ "$PLATFORM" == "macos" || "$PLATFORM" == "android" ]]; then
    if ! command -v rune >/dev/null 2>&1; then
        MISSING+=("rune: $INSTALL_CLI")
    elif [[ "$(rune --version 2>/dev/null)" != *"${REV:0:12}"* ]]; then
        MISSING+=("rune of revision ${REV:0:12}: $INSTALL_CLI --force")
    fi
fi

case "$PLATFORM" in
    macos)
        [[ "$(uname -s)" == "Darwin" ]] || MISSING+=("a Mac")
        need codesign "install the Xcode command line tools"
        need iconutil "part of macOS"
        need ditto "part of macOS"
        need_target aarch64-apple-darwin
        ;;
    ios-sim | ios)
        [[ "$(uname -s)" == "Darwin" ]] || MISSING+=("a Mac with Xcode")
        need xcrun "install Xcode"
        need codesign "install Xcode"
        need ditto "part of macOS"
        if [[ "$PLATFORM" == "ios" ]]; then
            need_target aarch64-apple-ios
            need xcodebuild "install Xcode"
            need plutil "part of macOS"
            need sips "part of macOS"
            need sw_vers "part of macOS"
            [[ "$NO_SIGN" -eq 1 ]] || need security "part of macOS"
            xcrun --find actool >/dev/null 2>&1 || MISSING+=("actool: install Xcode and select it with xcode-select")
        else
            need_target aarch64-apple-ios-sim
        fi
        ;;
    android)
        if [[ -z "${ANDROID_HOME:-}" ]]; then
            ANDROID_HOME="$HOME/Library/Android/sdk"
            [[ -d "$ANDROID_HOME" ]] || ANDROID_HOME="$HOME/Android/Sdk"
        fi
        export ANDROID_HOME
        export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/$NDK_VERSION"
        sdk_install="sdkmanager --install"
        [[ -d "$ANDROID_NDK_HOME" ]] || MISSING+=("NDK: $sdk_install 'ndk;$NDK_VERSION'")
        [[ -d "$ANDROID_HOME/build-tools/$BUILD_TOOLS_VERSION" ]] ||
            MISSING+=("build tools: $sdk_install 'build-tools;$BUILD_TOOLS_VERSION'")
        [[ -f "$ANDROID_HOME/platforms/android-$ANDROID_PLATFORM/android.jar" ]] ||
            MISSING+=("platform: $sdk_install 'platforms;android-$ANDROID_PLATFORM'")

        jdk_ok() { [[ -x "$1/bin/javac" && "$("$1/bin/javac" -version 2>&1)" == "javac $JDK_MAJOR"* ]]; }
        if ! jdk_ok "${JAVA_HOME:-}"; then
            for dir in "$(/usr/libexec/java_home -v "$JDK_MAJOR" 2>/dev/null || true)" \
                "/Library/Java/JavaVirtualMachines/openjdk-$JDK_MAJOR.jdk/Contents/Home" \
                "/usr/lib/jvm/java-$JDK_MAJOR-openjdk-amd64"; do
                if jdk_ok "$dir"; then
                    JAVA_HOME="$dir"
                    break
                fi
            done
        fi
        if jdk_ok "${JAVA_HOME:-}"; then
            export JAVA_HOME
            export PATH="$JAVA_HOME/bin:$PATH"
        else
            MISSING+=("JDK $JDK_MAJOR: set JAVA_HOME")
        fi

        kotlin_dir="$HOME/.local/opt/kotlin-$KOTLIN_VERSION/kotlinc/bin"
        if [[ -x "$kotlin_dir/kotlinc" ]]; then export PATH="$kotlin_dir:$PATH"; fi
        if ! command -v kotlinc >/dev/null 2>&1; then
            MISSING+=("Kotlin $KOTLIN_VERSION: put kotlinc on PATH")
        elif [[ "$(kotlinc -version 2>&1)" != *"kotlinc-jvm $KOTLIN_VERSION"* ]]; then
            MISSING+=("Kotlin $KOTLIN_VERSION exactly (another kotlinc is on PATH)")
        fi
        need_target aarch64-linux-android
        ;;
esac
stop_if_missing

# ---- folders --------------------------------------------------------------------------------

TARGET_DIR="$(cargo metadata --manifest-path "$MANIFEST" --format-version 1 --no-deps --locked |
    python3 -I -S -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
OUT="${OUT:-$TARGET_DIR/rune-app}"
mkdir -p "$OUT/$PLATFORM"
DEST="$(cd "$OUT/$PLATFORM" && pwd)"
STAGE="$(mktemp -d "$DEST/.stage.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$STAGE/tmp"
export TMPDIR="$STAGE/tmp"

# ---- build environment ----------------------------------------------------------------------

# One switch for the identity compiled into the app.
unset MAHCODE_APP_ID MAHCODE_APP_NAME
FEATURES=""
if [[ "$CHANNEL" == "final" ]]; then
    export MAHCODE_APP_ID="$APP_ID"
else
    FEATURES="preview-id"
fi

# Release binaries must not carry the folders of the machine that built them.
if [[ "$PROFILE" == "release" ]]; then
    cargo_home="${CARGO_HOME:-$HOME/.cargo}"
    sysroot="$(rustc --print sysroot)"
    flags=()
    cflags="${CFLAGS:-}"
    # The last matching prefix wins, so the general one comes first.
    for map in "$HOME=/home" "$sysroot=/rust" "$cargo_home=/cargo" "$ROOT=/src" "$TARGET_DIR=/target"; do
        flags+=("--remap-path-prefix=$map")
        cflags="$cflags -ffile-prefix-map=$map"
    done
    # shellcheck disable=SC2206
    flags+=(${RUSTFLAGS:-})
    CARGO_ENCODED_RUSTFLAGS="$(printf '%s\x1f' "${flags[@]}")"
    export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS%$'\x1f'}"
    export CFLAGS="$cflags"
fi

# Runs a tool with every signing value blanked out of its output.
quiet_secrets() {
    "$@" 2>&1 | python3 -I -S -u -c '
import os, sys
names = ("APPLE_SIGN_IDENTITY", "RUNE_BUNDLE_SIGN_IDENTITY", "APPLE_PROVISIONING_PROFILE",
         "APPLE_MACOS_PROVISIONING_PROFILE",
         "APPLE_NOTARY_PROFILE", "APPLE_NOTARY_KEY", "APPLE_NOTARY_KEY_ID",
         "APPLE_NOTARY_ISSUER_ID", "RUNE_ANDROID_KEYSTORE", "RUNE_ANDROID_STORE_PASS",
         "RUNE_ANDROID_KEYSTORE_PASS", "RUNE_ANDROID_KEY_ALIAS", "RUNE_ANDROID_KEY_PASS")
secrets = sorted((os.environ[n].encode() for n in names if len(os.environ.get(n, "")) > 2),
                 key=len, reverse=True)
for line in iter(sys.stdin.buffer.readline, b""):
    for secret in secrets:
        line = line.replace(secret, b"***")
    sys.stdout.buffer.write(line)
    sys.stdout.buffer.flush()
'
}

# ---- icons ----------------------------------------------------------------------------------

# render <svg> <size> <png>
render() {
    case "$RASTER" in
        rsvg) rsvg-convert -w "$2" -h "$2" -o "$3" "$1" ;;
        magick) magick -background none -density 384 "$1" -resize "$2x$2" "PNG32:$3" ;;
        sips) sips -s format png -z "$2" "$2" "$1" --out "$3" >/dev/null ;;
    esac
    [[ -s "$3" ]] || die "could not draw the icon"
}

# Phones cut the corners themselves, so they get the artwork filling the whole square.
full_bleed_svg() {
    sed -e 's/viewBox="0 0 1024 1024"/viewBox="100 100 824 824"/' \
        -e 's/ rx="195"//' -e 's/ stroke="#252c38" stroke-width="16"//' "$ICON_SVG" >"$1"
    grep -q 'viewBox="100 100 824 824"' "$1" && ! grep -q 'rx="195"' "$1" ||
        die "macos/AppIcon.svg changed: adapt full_bleed_svg"
}

SUFFIX=""
[[ "$PROFILE" == "release" ]] || SUFFIX="-debug"
if [[ "$CHANNEL" == "final" ]]; then
    MAC_ZIP="mahcode-app-$VERSION-aarch64-apple-darwin$SUFFIX.zip"
    MAC_DMG="mahcode-$VERSION-arm64$SUFFIX.dmg"
    BASE="mahcode-$VERSION"
else
    MAC_ZIP="mahcode-native-$VERSION-aarch64-apple-darwin$SUFFIX.zip"
    MAC_DMG="mahcode-native-$VERSION-arm64$SUFFIX.dmg"
    BASE="mahcode-native-$VERSION"
fi
PRODUCTS=()

# ---- platforms ------------------------------------------------------------------------------

# notarize <file>: sends it to Apple and waits.
notarize() {
    local auth=()
    if [[ -n "${APPLE_NOTARY_PROFILE:-}" ]]; then
        auth=(--keychain-profile "$APPLE_NOTARY_PROFILE")
    else
        auth=(--key "$APPLE_NOTARY_KEY" --key-id "${APPLE_NOTARY_KEY_ID:-}"
            --issuer "${APPLE_NOTARY_ISSUER_ID:-}")
    fi
    quiet_secrets xcrun notarytool submit "$1" "${auth[@]}" --wait
}

# `rune bundle` signs by itself and has no place for a file in Contents, so an app with push is
# signed again here, with the profile inside, and packaged after that.
sign_with_push() {
    local app="$STAGE/bundle/$APP_NAME.app" identity="${APPLE_SIGN_IDENTITY:-${RUNE_BUNDLE_SIGN_IDENTITY:-}}"
    cp "$MAC_PROFILE" "$app/Contents/embedded.provisionprofile"
    write_push_entitlements "$STAGE/push.entitlements"
    quiet_secrets codesign --force --options runtime --timestamp \
        --entitlements "$STAGE/push.entitlements" --sign "$identity" "$app"
    quiet_secrets codesign --verify --strict "$app"

    rm -f "$STAGE"/bundle/*.zip "$STAGE"/bundle/*.dmg
    local zip="$STAGE/bundle/app.zip"
    ditto -c -k --keepParent "$app" "$zip"
    [[ -n "${APPLE_NOTARY_PROFILE:-}${APPLE_NOTARY_KEY:-}" ]] || return 0
    notarize "$zip"
    xcrun stapler staple "$app"
    rm "$zip"
    ditto -c -k --keepParent "$app" "$zip"

    mkdir "$STAGE/dmg"
    ditto "$app" "$STAGE/dmg/$APP_NAME.app"
    ln -s /Applications "$STAGE/dmg/Applications"
    local dmg="$STAGE/bundle/app.dmg"
    hdiutil create -quiet -volname "$APP_NAME" -srcfolder "$STAGE/dmg" -format UDZO "$dmg"
    quiet_secrets codesign --force --timestamp --sign "$identity" "$dmg"
    notarize "$dmg"
    xcrun stapler staple "$dmg"
}

build_macos() {
    export MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS"
    local iconset="$STAGE/AppIcon.iconset" size
    mkdir -p "$iconset"
    for size in 16 32 128 256 512; do
        render "$ICON_SVG" "$size" "$iconset/icon_${size}x${size}.png"
        render "$ICON_SVG" "$((size * 2))" "$iconset/icon_${size}x${size}@2x.png"
    done
    iconutil -c icns "$iconset" -o "$STAGE/AppIcon.icns"

    local formats="app,app-zip" expected_dmg=0
    local args=(--manifest-path "$MANIFEST" --target aarch64-apple-darwin --target-dir "$TARGET_DIR"
        --name "$APP_NAME" --id "$APP_ID" --version "$VERSION" --build-version "$BUILD_NUMBER"
        --min-macos "$MIN_MACOS" --scheme mahcode --icon "$STAGE/AppIcon.icns" --out-dir "$STAGE/bundle")
    [[ -z "$FEATURES" ]] || args+=(--features "$FEATURES")
    [[ "$PROFILE" == "release" ]] || args+=(--debug)
    if [[ -n "$MAC_PROFILE" ]]; then
        # Packaged and notarized by sign_with_push.
        formats="app"
        [[ -z "${APPLE_NOTARY_PROFILE:-}${APPLE_NOTARY_KEY:-}" ]] || expected_dmg=1
    elif [[ -z "${APPLE_SIGN_IDENTITY:-}${RUNE_BUNDLE_SIGN_IDENTITY:-}" ]]; then
        args+=(--sign-identity -)
    elif [[ -n "${APPLE_NOTARY_PROFILE:-}${APPLE_NOTARY_KEY:-}" ]]; then
        args+=(--notarize)
        formats="app,app-zip,dmg"
        expected_dmg=1
    fi
    quiet_secrets rune bundle "${args[@]}" --format "$formats"
    [[ -z "$MAC_PROFILE" ]] || sign_with_push

    rm -rf "${DEST:?}/$APP_NAME.app"
    ditto "$STAGE/bundle/$APP_NAME.app" "$DEST/$APP_NAME.app"
    mv "$STAGE"/bundle/*.zip "$DEST/$MAC_ZIP"
    PRODUCTS+=("$DEST/$APP_NAME.app" "$DEST/$MAC_ZIP")
    if [[ "$expected_dmg" -eq 1 ]]; then
        mv "$STAGE"/bundle/*.dmg "$DEST/$MAC_DMG"
        PRODUCTS+=("$DEST/$MAC_DMG")
    fi
}

# 1024x1024 app icon for actool. App Store Connect rejects an alpha channel; a round trip
# through JPEG drops it.
ios_asset_catalog() {
    local set="$1/AppIcon.appiconset"
    mkdir -p "$set"
    sips -s format jpeg -s formatOptions best "$STAGE/icon.png" --out "$STAGE/icon.jpg" >/dev/null
    sips -s format png "$STAGE/icon.jpg" --out "$set/icon.png" >/dev/null
    [[ "$(sips -g hasAlpha "$set/icon.png")" == *"hasAlpha: no"* ]] || die "the app icon still has alpha"
    echo '{"images":[{"filename":"icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],"info":{"author":"xcode","version":1}}' >"$set/Contents.json"
    echo '{"info":{"author":"xcode","version":1}}' >"$1/Contents.json"
}

ios_privacy_manifest() {
    cat >"$1" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>NSPrivacyTracking</key>
    <false/>
    <key>NSPrivacyTrackingDomains</key>
    <array/>
    <key>NSPrivacyCollectedDataTypes</key>
    <array/>
    <key>NSPrivacyAccessedAPITypes</key>
    <array>
        <dict>
            <key>NSPrivacyAccessedAPIType</key>
            <string>NSPrivacyAccessedAPICategoryFileTimestamp</string>
            <key>NSPrivacyAccessedAPITypeReasons</key>
            <array>
                <string>C617.1</string>
                <string>3B52.1</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
PLIST
}

# What App Store Connect wants and Rune's ios-app does not write: the compiled icon and the
# Info.plist keys Xcode would add. Changes the bundle, so it runs before signing.
ios_store_fixes() {
    local app="$1" xcode_plist
    ios_asset_catalog "$STAGE/Assets.xcassets"
    xcrun actool "$STAGE/Assets.xcassets" --compile "$app" --platform iphoneos \
        --minimum-deployment-target "$MIN_IOS" --target-device iphone --target-device ipad \
        --app-icon AppIcon --output-partial-info-plist "$STAGE/icon.plist" >"$STAGE/actool.log" ||
        { cat "$STAGE/actool.log" >&2; die "actool failed"; }
    [[ -f "$app/Assets.car" ]] || die "actool made no Assets.car"

    # The values of the Xcode that builds.
    xcode_plist="$(xcode-select -p)/../Info.plist"
    local sdk_version sdk_build dtxcode dtcompiler xcode_build os_build
    sdk_version="$(xcrun --sdk iphoneos --show-sdk-version)"
    sdk_build="$(xcrun --sdk iphoneos --show-sdk-build-version)"
    xcode_build="$(xcodebuild -version | sed -n 's/^Build version //p')"
    dtxcode="$(plutil -extract DTXcode raw "$xcode_plist")"
    dtcompiler="$(plutil -extract DTCompiler raw "$xcode_plist")"
    os_build="$(sw_vers -buildVersion)"

    python3 -I -S - "$app/Info.plist" "$STAGE/icon.plist" \
        "DTPlatformName=iphoneos" "DTPlatformVersion=$sdk_version" "DTPlatformBuild=$sdk_build" \
        "DTSDKName=iphoneos$sdk_version" "DTSDKBuild=$sdk_build" "DTXcode=$dtxcode" \
        "DTXcodeBuild=$xcode_build" "DTCompiler=$dtcompiler" "BuildMachineOSBuild=$os_build" <<'PY'
import plistlib, sys
path, icon, *pairs = sys.argv[1:]
with open(path, "rb") as f:
    info = plistlib.load(f)
with open(icon, "rb") as f:
    info.update(plistlib.load(f))
for key, value in (p.split("=", 1) for p in pairs):
    if not value:
        sys.exit(f"rune-app-build: no value for {key}")
    info[key] = value
info["CFBundleSupportedPlatforms"] = ["iPhoneOS"]
info["ITSAppUsesNonExemptEncryption"] = False
info["NSLocalNetworkUsageDescription"] = (
    "mahcode connects to the mahcode daemon running on a computer in your local network.")
with open(path, "wb") as f:
    plistlib.dump(info, f, fmt=plistlib.FMT_BINARY)
PY
    plutil -lint "$app/Info.plist" "$app/PrivacyInfo.xcprivacy" >/dev/null
}

# Signs the app with what its profile grants and packs the .ipa.
ios_sign_and_pack() {
    local app="$1" ipa="$2"
    cp "$APPLE_PROVISIONING_PROFILE" "$app/embedded.mobileprovision"
    xattr -cr "$app"
    quiet_secrets codesign --force --sign "$APPLE_SIGN_IDENTITY" \
        --entitlements "$STAGE/entitlements.plist" --generate-entitlement-der "$app"
    quiet_secrets codesign --verify --strict "$app"
    mkdir -p "$STAGE/Payload"
    ditto --norsrc "$app" "$STAGE/Payload/$(basename "$app")"
    rm -f "$ipa"
    ditto -c -k --norsrc --keepParent "$STAGE/Payload" "$ipa"
}

build_ios() {
    local ios_app
    ios_app="$(cargo metadata --manifest-path "$MANIFEST" --format-version 1 --locked |
        python3 -I -S -c 'import json,os,sys
for p in json.load(sys.stdin)["packages"]:
    if p["name"] == "rune":
        print(os.path.normpath(os.path.join(p["manifest_path"], "../../../scripts/ios-app")))
        break')"
    [[ -x "$ios_app" ]] || die "scripts/ios-app not found in the Rune checkout"

    full_bleed_svg "$STAGE/icon.svg"
    render "$STAGE/icon.svg" 1024 "$STAGE/icon.png"

    local args=(--manifest-path "$MANIFEST" --package mahcode-app --bin mahcode-app
        --name "$APP_NAME" --display-name "$APP_NAME" --bundle-id "$APP_ID"
        --version "$VERSION" --build-number "$BUILD_NUMBER" --deployment-target "$MIN_IOS"
        "--$PROFILE" --out "$STAGE/bundle")
    [[ -z "$FEATURES" ]] || args+=(--features "$FEATURES")

    local product=""
    if [[ "$PLATFORM" == "ios" ]]; then
        if [[ "$NO_SIGN" -eq 0 ]]; then
            # The app is signed with the entitlements its profile grants. A wildcard keychain
            # group stays out: the app then has only its own, as in an Xcode export.
            security cms -D -i "$APPLE_PROVISIONING_PROFILE" >"$STAGE/profile.plist" 2>/dev/null ||
                die "cannot read the provisioning profile"
            python3 -I -S - "$STAGE/profile.plist" "$STAGE/entitlements.plist" <<'PY' ||
import plistlib, sys
with open(sys.argv[1], "rb") as f:
    entitlements = plistlib.load(f).get("Entitlements")
if not entitlements:
    sys.exit(1)
if any("*" in group for group in entitlements.get("keychain-access-groups", [])):
    del entitlements["keychain-access-groups"]
with open(sys.argv[2], "wb") as f:
    plistlib.dump(entitlements, f)
PY
                die "the provisioning profile has no entitlements"
            product="$DEST/$BASE-ios$SUFFIX.ipa"
        fi
        ios_privacy_manifest "$STAGE/PrivacyInfo.xcprivacy"
        args+=(--target device --no-sign --privacy-manifest "$STAGE/PrivacyInfo.xcprivacy")
    else
        product="$DEST/$BASE-ios-sim$SUFFIX.zip"
        args+=(--target sim --no-sign --icon "$STAGE/icon.png")
    fi
    CARGO_TARGET_DIR="$TARGET_DIR" quiet_secrets "$ios_app" "${args[@]}"

    local app="$STAGE/bundle/$APP_NAME.app"
    # Add the scheme to Rune's generated plist before either device or simulator signing.
    plutil -insert CFBundleURLTypes -json \
        "[{\"CFBundleURLName\":\"$APP_ID.pair\",\"CFBundleURLSchemes\":[\"mahcode\"]}]" "$app/Info.plist"
    # For the QR scanner of the pairing window. Not in Cargo.toml: the Mac app has no camera use.
    plutil -replace NSCameraUsageDescription -string \
        "mahcode uses the camera to scan the pairing QR code." "$app/Info.plist"
    if [[ "$PLATFORM" == "ios" ]]; then
        ios_store_fixes "$app"
        [[ "$NO_SIGN" -eq 1 ]] || ios_sign_and_pack "$app" "$product"
    else
        codesign --force --sign - --timestamp=none "$app"
        codesign --verify --strict "$app"
    fi

    rm -rf "${DEST:?}/$APP_NAME.app"
    ditto "$STAGE/bundle/$APP_NAME.app" "$DEST/$APP_NAME.app"
    if [[ "$PLATFORM" == "ios-sim" ]]; then
        rm -f "$product"
        ditto -c -k --norsrc --keepParent "$DEST/$APP_NAME.app" "$product"
    fi
    PRODUCTS+=("$DEST/$APP_NAME.app")
    [[ -z "$product" ]] || PRODUCTS+=("$product")
    if [[ "$NO_SIGN" -eq 1 ]]; then
        echo "UNSIGNED: this app cannot be installed on a device or uploaded."
    fi
}

build_android() {
    # With resources, Rune compiles an `R.java` in the id's package, and javac rejects a
    # package with a Java keyword in it. Such an id (`dev.mahcode.native`) gets no icon.
    local icon=1
    case ".$APP_ID." in
        *.native.* | *.new.* | *.default.* | *.public.* | *.package.* | *.int.*) icon=0 ;;
    esac

    # The manifest in the repository carries the preview identity; the build gets a copy.
    local preview_id preview_name icon_attribute=""
    preview_id="$(rust_const PREVIEW_APP_ID)"
    preview_name="$(rust_const PREVIEW_DISPLAY_NAME)"
    [[ "$icon" -eq 0 ]] || icon_attribute=' android:icon="@mipmap\/ic_launcher"'
    sed -e "s/\"${preview_id//./\\.}\([\".]\)/\"$APP_ID\1/g" \
        -e "s/android:label=\"$preview_name\"/android:label=\"$APP_NAME\"$icon_attribute/" \
        "$APP_DIR/AndroidManifest.xml" >"$STAGE/AndroidManifest.xml"
    grep -q "package=\"$APP_ID\"" "$STAGE/AndroidManifest.xml" &&
        grep -q "android:label=\"$APP_NAME\"" "$STAGE/AndroidManifest.xml" ||
        die "AndroidManifest.xml does not carry the preview id and label"

    local args=(--manifest-path "$MANIFEST" --android-manifest "$STAGE/AndroidManifest.xml"
        --target-dir "$TARGET_DIR" --out-dir "$STAGE/apk")
    if [[ "$icon" -eq 1 ]]; then
        cp -R "$APP_DIR/packaging/android/res" "$STAGE/res"
        mkdir -p "$STAGE/res/mipmap-xxxhdpi"
        full_bleed_svg "$STAGE/icon.svg"
        render "$STAGE/icon.svg" 432 "$STAGE/res/mipmap-xxxhdpi/ic_launcher_foreground.png"
        args+=(--res "$STAGE/res")
    else
        echo "WARNING: no launcher icon: '$APP_ID' contains a Java keyword, so resources cannot be compiled" >&2
    fi
    [[ -z "$FEATURES" ]] || args+=(--features "$FEATURES")
    [[ "$PROFILE" != "release" ]] || args+=(--release --strip symbols)
    if [[ -n "${RUNE_ANDROID_KEYSTORE:-}" ]]; then
        echo "Signing with the keystore from the environment"
    else
        echo "Signing with the debug key"
    fi
    quiet_secrets rune android build "${args[@]}"

    local product="$DEST/$BASE-android-arm64$SUFFIX.apk"
    mv "$STAGE"/apk/*.apk "$product"
    PRODUCTS+=("$product")
}

echo "Building $APP_NAME ($APP_ID) $VERSION ($BUILD_NUMBER) for $PLATFORM, $PROFILE"
case "$PLATFORM" in
    macos) build_macos ;;
    ios-sim | ios) build_ios ;;
    android) build_android ;;
esac

echo "Done:"
printf '  %s\n' "${PRODUCTS[@]}"
