#!/usr/bin/env bash
# One-time setup: create a local self-signed code-signing identity for the
# macOS app, in its own keychain, and point local.env at it.
#
# Why: ad-hoc signatures change on every build, so macOS Keychain
# "Always Allow" grants stop matching and mahcode.app asks for your login
# password for its stored tokens after each rebuild. A stable identity keeps
# the app's designated requirement constant, so one "Always Allow" sticks.
#
# Run it yourself in a terminal (not via an agent):  ./scripts/macos-signing-setup.sh
set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NAME="mahcode Local Signing"
DIR="$HOME/.config/mahcode/signing"
KC="$DIR/mahcode-signing.keychain-db"

mkdir -p "$DIR"
chmod 700 "$DIR"
cd "$DIR"

if security find-identity -v -p codesigning "$KC" 2>/dev/null | grep -q "$NAME"; then
    echo "==> Identity \"$NAME\" already exists and is trusted in $KC"
elif security find-identity -p codesigning "$KC" 2>/dev/null | grep -q "$NAME"; then
    echo "==> Identity \"$NAME\" exists; trusting for code signing in $KC..."
    if [[ -f cert.pem ]]; then
        security add-trusted-cert -r trustRoot -p codeSign -k "$KC" cert.pem >/dev/null 2>&1 || true
    fi
else
    [[ -f kc-pass ]] || (umask 077; openssl rand -hex 24 > kc-pass)
    KP="$(cat kc-pass)"
    cat > cs.cnf <<EOF
[req]
distinguished_name=dn
x509_extensions=ext
prompt=no
[dn]
CN=$NAME
[ext]
basicConstraints=critical,CA:false
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,codeSigning
EOF
    (umask 077; openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 3650 -config cs.cnf 2>/dev/null)
    P12_PASS="$(openssl rand -hex 12)"
    openssl pkcs12 -export -legacy -inkey key.pem -in cert.pem -out id.p12 -passout "pass:$P12_PASS" 2>/dev/null \
        || openssl pkcs12 -export -inkey key.pem -in cert.pem -out id.p12 -passout "pass:$P12_PASS"
    [[ -f "$KC" ]] || security create-keychain -p "$KP" "$KC"
    security unlock-keychain -p "$KP" "$KC"
    security set-keychain-settings "$KC"   # no auto-lock
    security import id.p12 -k "$KC" -P "$P12_PASS" -T /usr/bin/codesign >/dev/null
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KP" "$KC" >/dev/null
    # Trust the cert for code signing in this private keychain (requires no admin/sudo prompt)
    security add-trusted-cert -r trustRoot -p codeSign -k "$KC" cert.pem >/dev/null 2>&1 || true
    rm -f key.pem id.p12
    chmod 600 ./*
    echo "==> Created identity \"$NAME\" in $KC"
fi

# Add the keychain to the user search list (keeps existing ones).
if ! security list-keychains -d user | grep -q "$KC"; then
    existing=()
    while IFS= read -r line; do
        line="${line//\"/}"; line="${line#"${line%%[![:space:]]*}"}"
        [[ -n "$line" ]] && existing+=("$line")
    done < <(security list-keychains -d user)
    security list-keychains -d user -s "${existing[@]}" "$KC"
fi

ENV_FILE="$PROJECT_ROOT/local.env"
touch "$ENV_FILE"; chmod 600 "$ENV_FILE"
if ! grep -q '^MAHCODE_CODESIGN_IDENTITY=' "$ENV_FILE"; then
    printf '\nMAHCODE_CODESIGN_IDENTITY="%s"\nMAHCODE_CODESIGN_KEYCHAIN="%s"\n' "$NAME" "$KC" >> "$ENV_FILE"
fi
echo "==> local.env points at \"$NAME\". Now run: ./scripts/macos-app.sh --install"
echo "    Then open mahcode once and click \"Always Allow\" on each Keychain prompt (last time)."
