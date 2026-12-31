#!/usr/bin/env bash
set -euo pipefail

# Build the native macOS thin client (mahcode.app): Swift + AppKit + WKWebView
# hosting frontend/dist. Apple Silicon, macOS 13+. Needs only the Command Line
# Tools (swiftc, codesign, sips, iconutil) and npm.
#
# Usage: ./scripts/macos-app.sh [--skip-web] [--install] [--dmg|--no-dmg] [--notarize] [--test]
#   --skip-web  reuse the existing frontend/dist instead of running `npm run build`
#   --dmg       produce target/macos/mahcode-<version>-arm64.dmg (default: on)
#   --no-dmg    skip creating the .dmg disk image
#   --notarize  submit the signed .dmg to Apple's notary service, staple, and
#               verify with spctl (requires --dmg, a "Developer ID Application:"
#               MAHCODE_CODESIGN_IDENTITY, and MAHCODE_NOTARY_PROFILE or
#               MAHCODE_NOTARY_KEY / MAHCODE_NOTARY_KEY_ID / MAHCODE_NOTARY_ISSUER)
#   --install   copy the app to /Applications/mahcode.app (or ~/Applications when
#               /Applications is not writable; override with MAHCODE_APP_DIR) and
#               register it with LaunchServices (Spotlight/Raycast, mahcode:// links)
#   --test      build and run the Swift unit-test harness (macos/Tests), then exit
#
# MAHCODE_DEVID_PROFILE (optional): a Developer ID provisioning profile with Push
# Notifications. With a "Developer ID Application:" identity the app is built
# with push; without it, as before.

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MACOS_DIR="$PROJECT_ROOT/macos"
FRONTEND_DIR="$PROJECT_ROOT/frontend"
OUT_DIR="$PROJECT_ROOT/target/macos"

# shellcheck source=scripts/local-env.sh
. "$PROJECT_ROOT/scripts/local-env.sh"
load_local_env "$PROJECT_ROOT"
# Code-signing identity. Ad-hoc ("-") changes the signature on every build, so
# macOS Keychain "Always Allow" grants stop matching and the app re-prompts for
# its stored tokens after each rebuild. Set MAHCODE_CODESIGN_IDENTITY (in
# local.env) to a stable self-signed or Developer ID identity to avoid that.
SIGN_ID="${MAHCODE_CODESIGN_IDENTITY:--}"
# Keychain made by scripts/macos-signing-setup.sh: unlock it with its stored password.
KEYCHAIN_FLAG=()
if [[ -n "${MAHCODE_CODESIGN_KEYCHAIN:-}" && -f "$MAHCODE_CODESIGN_KEYCHAIN" ]]; then
    KEYCHAIN_FLAG=(--keychain "$MAHCODE_CODESIGN_KEYCHAIN")
    if [[ -f "$(dirname "$MAHCODE_CODESIGN_KEYCHAIN")/kc-pass" ]]; then
        security unlock-keychain -p "$(cat "$(dirname "$MAHCODE_CODESIGN_KEYCHAIN")/kc-pass")" "$MAHCODE_CODESIGN_KEYCHAIN" 2>/dev/null || true
    else
        security unlock-keychain -p "" "$MAHCODE_CODESIGN_KEYCHAIN" 2>/dev/null || true
    fi
fi
APP="$OUT_DIR/mahcode.app"
TARGET="arm64-apple-macos13.0"
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

SKIP_WEB=0
INSTALL=0
RUN_TESTS=0
MAKE_DMG=1
NOTARIZE=0
for arg in "$@"; do
    case "$arg" in
        --skip-web) SKIP_WEB=1 ;;
        --install) INSTALL=1 ;;
        --test) RUN_TESTS=1 ;;
        --dmg) MAKE_DMG=1 ;;
        --no-dmg) MAKE_DMG=0 ;;
        --notarize) NOTARIZE=1 ;;
        -h|--help) sed -n '4,24p' "$0"; exit 0 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "error: the macOS app can only be built on macOS" >&2
    exit 1
fi
command -v swiftc >/dev/null || { echo "error: swiftc not found (xcode-select --install)" >&2; exit 1; }

mkdir -p "$OUT_DIR"

# Checked before the build; other identities cannot use a Developer ID profile.
PUSH_PROFILE=""
if [[ -n "${MAHCODE_DEVID_PROFILE:-}" && "$SIGN_ID" == "Developer ID Application: "* && "$RUN_TESTS" -eq 0 ]]; then
    # shellcheck source=scripts/macos-profile.sh
    . "$PROJECT_ROOT/scripts/macos-profile.sh"
    [[ -f "$MAHCODE_DEVID_PROFILE" ]] || { echo "error: MAHCODE_DEVID_PROFILE file not found: $MAHCODE_DEVID_PROFILE" >&2; exit 1; }
    require_push_profile "$MAHCODE_DEVID_PROFILE" "$(plutil -extract CFBundleIdentifier raw -o - "$MACOS_DIR/Info.plist")"
    PUSH_PROFILE="$MAHCODE_DEVID_PROFILE"
fi

if [[ "$RUN_TESTS" -eq 1 ]]; then
    echo "==> Building Swift tests"
    swiftc -O -target "$TARGET" -o "$OUT_DIR/mahcode-macos-tests" \
        "$MACOS_DIR/Tests/main.swift" \
        "$MACOS_DIR/Sources/WebAssets.swift" \
        "$MACOS_DIR/Sources/BridgeRequest.swift" \
        "$MACOS_DIR/Sources/DeepLinkQueue.swift" \
        "$MACOS_DIR/Sources/PushSupport.swift" \
        "$MACOS_DIR/Sources/WindowFocus.swift" \
        "$MACOS_DIR/Sources/Keychain.swift"
    codesign --force -s - "$OUT_DIR/mahcode-macos-tests" 2>/dev/null
    "$OUT_DIR/mahcode-macos-tests"
    exit $?
fi

NOTARY_ARGS=()
if [[ "$NOTARIZE" -eq 1 ]]; then
    if [[ "$MAKE_DMG" -eq 0 ]]; then
        echo "error: --notarize cannot be combined with --no-dmg" >&2
        exit 2
    fi
    if [[ "$SIGN_ID" != "Developer ID Application: "* ]]; then
        echo "error: --notarize requires MAHCODE_CODESIGN_IDENTITY set to a \"Developer ID Application: ...\" identity (got: $SIGN_ID)" >&2
        exit 1
    fi
    if [[ -n "${MAHCODE_NOTARY_PROFILE:-}" ]]; then
        NOTARY_ARGS=(-p "$MAHCODE_NOTARY_PROFILE")
    elif [[ -n "${MAHCODE_NOTARY_KEY:-}" && -n "${MAHCODE_NOTARY_KEY_ID:-}" && -n "${MAHCODE_NOTARY_ISSUER:-}" ]]; then
        if [[ ! -f "$MAHCODE_NOTARY_KEY" ]]; then
            echo "error: MAHCODE_NOTARY_KEY file not found: $MAHCODE_NOTARY_KEY" >&2
            exit 1
        fi
        NOTARY_ARGS=(-k "$MAHCODE_NOTARY_KEY" -d "$MAHCODE_NOTARY_KEY_ID" -i "$MAHCODE_NOTARY_ISSUER")
    else
        echo "error: --notarize requires MAHCODE_NOTARY_PROFILE or all of MAHCODE_NOTARY_KEY, MAHCODE_NOTARY_KEY_ID, MAHCODE_NOTARY_ISSUER" >&2
        exit 1
    fi
fi

if [[ "$SKIP_WEB" -eq 0 ]]; then
    echo "==> Building web UI (frontend/dist)"
    npm --prefix "$FRONTEND_DIR" run build
fi
[[ -f "$FRONTEND_DIR/dist/index.html" ]] || { echo "error: frontend/dist/index.html missing; run without --skip-web" >&2; exit 1; }

VERSION="$(tr -d '[:space:]' < "$PROJECT_ROOT/VERSION" 2>/dev/null || true)"
[[ -n "$VERSION" ]] || VERSION="0.0.0"
BUILD_NUMBER="$(tr -d '[:space:]' < "$PROJECT_ROOT/BUILD_NUMBER" 2>/dev/null || true)"
[[ -n "$BUILD_NUMBER" ]] || BUILD_NUMBER="1"

echo "==> Assembling $APP (version $VERSION, build $BUILD_NUMBER)"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

echo "==> Compiling Swift sources"
swiftc -O -target "$TARGET" -o "$APP/Contents/MacOS/mahcode" "$MACOS_DIR"/Sources/*.swift
strip -x "$APP/Contents/MacOS/mahcode" 2>/dev/null || true

cp "$MACOS_DIR/Info.plist" "$APP/Contents/Info.plist"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$APP/Contents/Info.plist"
plutil -replace CFBundleVersion -string "$BUILD_NUMBER" "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"

cp -R "$FRONTEND_DIR/dist" "$APP/Contents/Resources/web"
find "$APP/Contents/Resources/web" -name '.DS_Store' -delete

echo "==> Generating app icon"
ICON_WORK="$(mktemp -d)"
trap 'rm -rf "$ICON_WORK"' EXIT
ICONSET="$ICON_WORK/AppIcon.iconset"
mkdir -p "$ICONSET"
if sips -s format png -z 1024 1024 "$MACOS_DIR/AppIcon.svg" --out "$ICON_WORK/icon-1024.png" >/dev/null 2>&1; then
    for size in 16 32 128 256 512; do
        sips -z "$size" "$size" "$ICON_WORK/icon-1024.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
        double=$((size * 2))
        sips -z "$double" "$double" "$ICON_WORK/icon-1024.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"
else
    echo "    warning: could not rasterize macos/AppIcon.svg; building without an icon"
fi

TIMESTAMP_FLAG=()
if [[ "$SIGN_ID" != "-" ]]; then
    TIMESTAMP_FLAG=(--timestamp)
fi

echo "==> Code signing (hardened runtime)"
SIGN_ARGS=(--force --options runtime "${KEYCHAIN_FLAG[@]}" ${TIMESTAMP_FLAG[@]+"${TIMESTAMP_FLAG[@]}"} -s "$SIGN_ID")
# Sign nested binaries, frameworks, and bundles inside-out before the outer app bundle.
while IFS= read -r -d '' nested; do
    codesign "${SIGN_ARGS[@]}" "$nested"
done < <(
    find -d "$APP/Contents" \
        \( -name '*.dylib' -o -name '*.so' -o -name '*.framework' -o -name '*.xpc' -o -name '*.appex' -o -name '*.app' \
           -o \( -type f -perm -111 ! -path "$APP/Contents/MacOS/mahcode" \) \) -print0
)
codesign "${SIGN_ARGS[@]}" "$APP/Contents/MacOS/mahcode"
# Entitlements go on the outer app only, and only with the profile that allows them.
ENTITLEMENT_ARGS=()
if [[ -n "$PUSH_PROFILE" ]]; then
    cp "$PUSH_PROFILE" "$APP/Contents/embedded.provisionprofile"
    chmod 644 "$APP/Contents/embedded.provisionprofile"
    write_push_entitlements "$ICON_WORK/push.entitlements"
    ENTITLEMENT_ARGS=(--entitlements "$ICON_WORK/push.entitlements")
    echo "    with push notifications ($PROFILE_APP_ID)"
fi
codesign "${SIGN_ARGS[@]}" ${ENTITLEMENT_ARGS[@]+"${ENTITLEMENT_ARGS[@]}"} "$APP"
echo "==> Signed with: $([[ "$SIGN_ID" == "-" ]] && echo ad-hoc || echo "$SIGN_ID")"
codesign --verify --strict --deep "$APP"

SIZE="$(du -sh "$APP" | cut -f1)"
BIN_SIZE="$(du -h "$APP/Contents/MacOS/mahcode" | cut -f1)"
echo "==> Built $APP ($SIZE total, executable $BIN_SIZE)"

if [[ "$MAKE_DMG" -eq 1 ]]; then
    DMG="$OUT_DIR/mahcode-$VERSION-arm64.dmg"
    STAGE="$ICON_WORK/dmg"
    mkdir -p "$STAGE"
    ditto "$APP" "$STAGE/mahcode.app"
    ln -s /Applications "$STAGE/Applications"
    rm -f "$DMG"
    hdiutil create -quiet -volname "mahcode" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"
    codesign --force "${KEYCHAIN_FLAG[@]}" ${TIMESTAMP_FLAG[@]+"${TIMESTAMP_FLAG[@]}"} -s "$SIGN_ID" "$DMG"
    echo "==> Built $DMG ($(du -h "$DMG" | cut -f1))"

    if [[ "$NOTARIZE" -eq 1 ]]; then
        echo "==> Notarizing $DMG"
        NOTARY_RC=0
        NOTARY_OUT="$(xcrun notarytool submit "$DMG" "${NOTARY_ARGS[@]}" --wait --output-format json)" || NOTARY_RC=$?
        NOTARY_ID="$(printf '%s' "$NOTARY_OUT" | /usr/bin/python3 -c 'import json,sys; print(json.load(sys.stdin).get("id",""))' 2>/dev/null || true)"
        NOTARY_STATUS="$(printf '%s' "$NOTARY_OUT" | /usr/bin/python3 -c 'import json,sys; print(json.load(sys.stdin).get("status",""))' 2>/dev/null || true)"
        echo "    submission id: ${NOTARY_ID:-unknown} (status: ${NOTARY_STATUS:-unknown})"
        if [[ "$NOTARY_RC" -ne 0 || "$NOTARY_STATUS" != "Accepted" ]]; then
            if [[ -n "$NOTARY_ID" ]]; then
                xcrun notarytool log "$NOTARY_ID" "${NOTARY_ARGS[@]}" >&2 || true
            else
                echo "$NOTARY_OUT" >&2
            fi
            exit 1
        fi
        xcrun stapler staple "$DMG"
        xcrun stapler validate "$DMG"
        spctl -a -t open --context context:primary-signature -v "$DMG"
        echo "==> Notarized $DMG"
    fi
fi

if [[ "$INSTALL" -eq 1 ]]; then
    APP_DIR="${MAHCODE_APP_DIR:-/Applications}"
    if [[ -z "${MAHCODE_APP_DIR:-}" && ! -w "$APP_DIR" ]]; then
        APP_DIR="$HOME/Applications"
    fi
    DEST="$APP_DIR/mahcode.app"
    echo "==> Installing to $DEST"
    mkdir -p "$APP_DIR"
    if pgrep -f "$DEST/Contents/MacOS/mahcode" >/dev/null; then
        echo "    note: mahcode is running; quit and reopen it to load the new build"
    fi
    rm -rf "$DEST"
    ditto "$APP" "$DEST"
    # Keep exactly one installed copy: drop one left in the other Applications folder.
    for other in "/Applications/mahcode.app" "$HOME/Applications/mahcode.app"; do
        if [[ "$other" != "$DEST" && -d "$other" ]]; then
            "$LSREGISTER" -u "$other" >/dev/null 2>&1 || true
            rm -rf "$other" && echo "    removed duplicate $other"
        fi
    done
    # Drop the build-tree copy from LaunchServices so links and launchers use the installed app.
    "$LSREGISTER" -u "$APP" >/dev/null 2>&1 || true
    "$LSREGISTER" -f "$DEST"
    mdimport "$DEST" >/dev/null 2>&1 || true
    echo "==> Installed $DEST (launch it from Spotlight/Raycast as \"mahcode\")"
fi
