#!/bin/sh
set -eu

# Install prebuilt mahcode binary from GitHub Releases.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh
#
# Optional environment variables:
#   MAHCODE_VERSION      Specific version to install (e.g. 1.1.0 or v1.1.0); default: latest
#   MAHCODE_INSTALL_DIR  Destination directory for binary; default: $HOME/.local/bin

REPO="mahcodeorg/mahcode"
INSTALL_DIR="${MAHCODE_INSTALL_DIR:-$HOME/.local/bin}"

need_cmd() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "error: required command '$1' not found" >&2
        exit 1
    fi
}

need_cmd curl
need_cmd tar
need_cmd uname

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$ARCH" in
    x86_64|amd64) ARCH="x86_64" ;;
    aarch64|arm64) ARCH="aarch64" ;;
    *)
        echo "error: unsupported architecture '$ARCH'" >&2
        exit 1
        ;;
esac

case "$OS:$ARCH" in
    Darwin:aarch64) TARGET="aarch64-apple-darwin" ;;
    Linux:x86_64)   TARGET="x86_64-unknown-linux-gnu" ;;
    Linux:aarch64)  TARGET="aarch64-unknown-linux-gnu" ;;
    *)
        echo "error: unsupported platform '$OS/$ARCH' (supported: macOS arm64, Linux x86_64/arm64)" >&2
        exit 1
        ;;
esac

if [ -n "${MAHCODE_VERSION:-}" ]; then
    TAG="v${MAHCODE_VERSION#v}"
    API_URL="https://api.github.com/repos/${REPO}/releases/tags/${TAG}"
else
    API_URL="https://api.github.com/repos/${REPO}/releases/latest"
fi

RELEASE_JSON="$(curl -fsSL -H "Accept: application/vnd.github+json" "$API_URL")"
TAG="$(printf '%s\n' "$RELEASE_JSON" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
if [ -z "$TAG" ]; then
    echo "error: could not determine release tag from $API_URL" >&2
    exit 1
fi
VER="${TAG#v}"
ASSET="mahcode-${VER}-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"

TMPDIR="$(mktemp -d)"
trap 'rm -rf "$TMPDIR"' EXIT INT TERM

echo "==> Downloading ${ASSET} (${TAG})"
curl -fsSL "${BASE_URL}/${ASSET}" -o "${TMPDIR}/${ASSET}"
curl -fsSL "${BASE_URL}/SHA256SUMS" -o "${TMPDIR}/SHA256SUMS"

EXPECTED_SHA="$(awk -v f="$ASSET" '$2 == f || $2 == ("./" f) { print $1; exit }' "${TMPDIR}/SHA256SUMS")"
if [ -z "$EXPECTED_SHA" ]; then
    echo "error: checksum for ${ASSET} not found in SHA256SUMS" >&2
    exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL_SHA="$(sha256sum "${TMPDIR}/${ASSET}" | awk '{ print $1 }')"
elif command -v shasum >/dev/null 2>&1; then
    ACTUAL_SHA="$(shasum -a 256 "${TMPDIR}/${ASSET}" | awk '{ print $1 }')"
else
    echo "error: neither sha256sum nor shasum found to verify download" >&2
    exit 1
fi

if [ "$EXPECTED_SHA" != "$ACTUAL_SHA" ]; then
    echo "error: checksum mismatch for ${ASSET} (expected ${EXPECTED_SHA}, got ${ACTUAL_SHA})" >&2
    exit 1
fi
echo "==> Checksum verified (${ACTUAL_SHA})"

tar -xzf "${TMPDIR}/${ASSET}" -C "$TMPDIR"
BIN_SRC="${TMPDIR}/mahcode-${VER}-${TARGET}/mahcode"
if [ ! -f "$BIN_SRC" ]; then
    echo "error: binary not found in archive at ${BIN_SRC}" >&2
    exit 1
fi

if ! mkdir -p "$INSTALL_DIR" 2>/dev/null || [ ! -w "$INSTALL_DIR" ]; then
    echo "error: cannot write to '$INSTALL_DIR' (set MAHCODE_INSTALL_DIR to a writable directory)" >&2
    exit 1
fi

cp "$BIN_SRC" "${INSTALL_DIR}/mahcode"
chmod 0755 "${INSTALL_DIR}/mahcode"

echo "==> Installed $("${INSTALL_DIR}/mahcode" --version) to ${INSTALL_DIR}/mahcode"

case ":${PATH}:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
        echo ""
        echo "Note: ${INSTALL_DIR} is not in your PATH. Add it to your shell profile:"
        echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
        ;;
esac
