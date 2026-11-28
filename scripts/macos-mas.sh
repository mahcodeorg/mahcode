#!/usr/bin/env bash
set -euo pipefail

# Build the macOS thin client for the Mac App Store / TestFlight: sandboxed,
# signed with the "3rd Party Mac Developer" identities, packaged as a signed
# .pkg and (with --upload) sent to App Store Connect with the API key.
#
# Usage: ./scripts/macos-mas.sh [--version X.Y.Z] [--build N] [--skip-web] [--upload]
#   --version / --build default to root VERSION and BUILD_NUMBER files.
#
# Needs (see frontend/README.md, "TestFlight"):
#   - keychain identities "3rd Party Mac Developer Application/Installer"
#   - Mac App Store profile for dev.mahcode.app at $MAS_PROFILE
#   - the macOS platform added to the "mahcode" app record in App Store Connect
#   - App Store Connect API key at $ASC_KEY_PATH

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUNDLE_ID="dev.mahcode.app"
TEAM_ID="N853W9Q344"
APP_CERT="${MAS_APP_CERT:-3rd Party Mac Developer Application: Evgeny Nesterov ($TEAM_ID)}"
PKG_CERT="${MAS_PKG_CERT:-3rd Party Mac Developer Installer: Evgeny Nesterov ($TEAM_ID)}"
MAS_PROFILE="${MAS_PROFILE:-$HOME/apple-signing/mahcode-mas.provisionprofile}"
ASC_KEY_PATH="${ASC_KEY_PATH:-$HOME/apple-signing/AuthKey_PNX776L4UV.p8}"
ASC_KEY_ID="${ASC_KEY_ID:-PNX776L4UV}"
ASC_ISSUER_ID="${ASC_ISSUER_ID:-b0b6e5ca-3cd8-43b6-992e-5c53e65b03ae}"
ENTITLEMENTS="$PROJECT_ROOT/macos/entitlements.mas.plist"
DIST="$PROJECT_ROOT/target/macos-mas"

VERSION="$(tr -d '[:space:]' < "$PROJECT_ROOT/VERSION" 2>/dev/null || true)"
BUILD="$(tr -d '[:space:]' < "$PROJECT_ROOT/BUILD_NUMBER" 2>/dev/null || true)"
SKIP_WEB=()
UPLOAD=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --version) shift; VERSION="${1:-}" ;;
        --build) shift; BUILD="${1:-}" ;;
        --skip-web) SKIP_WEB=(--skip-web) ;;
        --upload) UPLOAD=1 ;;
        -h|--help) sed -n '4,16p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done
[[ -n "$VERSION" && -n "$BUILD" ]] || { echo "error: VERSION/BUILD_NUMBER missing and --version/--build not provided" >&2; exit 2; }

for cert in "$APP_CERT" "$PKG_CERT"; do
    security find-identity -v | grep -qF "$cert" || { echo "error: missing signing identity: $cert" >&2; exit 1; }
done
[[ -f "$MAS_PROFILE" ]] || { echo "error: missing Mac App Store profile: $MAS_PROFILE" >&2; exit 1; }

echo "==> Building the thin client"
"$PROJECT_ROOT/scripts/macos-app.sh" --no-dmg "${SKIP_WEB[@]}"

rm -rf "$DIST"
mkdir -p "$DIST"
APP="$DIST/mahcode.app"
ditto "$PROJECT_ROOT/target/macos/mahcode.app" "$APP"
PLIST="$APP/Contents/Info.plist"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$PLIST"
plutil -replace CFBundleVersion -string "$BUILD" "$PLIST"
plutil -replace ITSAppUsesNonExemptEncryption -bool NO "$PLIST"
cp "$MAS_PROFILE" "$APP/Contents/embedded.provisionprofile"
# The store rejects owner-only files in the package (90255); the profile copy is 0600.
chmod -R u+rwX,go+rX "$APP"

echo "==> Signing for the App Store (sandbox)"
codesign --force --timestamp --sign "$APP_CERT" --entitlements "$ENTITLEMENTS" "$APP"
codesign --verify --deep --strict "$APP"

PKG="$DIST/mahcode-$VERSION-$BUILD-mas.pkg"
echo "==> Packaging $PKG"
productbuild --component "$APP" /Applications --sign "$PKG_CERT" "$PKG" >/dev/null

ALTOOL=(xcrun altool --type macos --apiKey "$ASC_KEY_ID" --apiIssuer "$ASC_ISSUER_ID")
export API_PRIVATE_KEYS_DIR
API_PRIVATE_KEYS_DIR="$(dirname "$ASC_KEY_PATH")"
echo "==> Validating with App Store Connect"
"${ALTOOL[@]}" --validate-app -f "$PKG"
if [[ "$UPLOAD" -eq 1 ]]; then
    echo "==> Uploading"
    "${ALTOOL[@]}" --upload-app -f "$PKG"
fi
echo "==> Done: $PKG"
