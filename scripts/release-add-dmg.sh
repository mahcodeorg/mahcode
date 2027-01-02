#!/usr/bin/env bash
# Add a notarized disk image to an existing release by hand:
#
#   ./scripts/release-add-dmg.sh target/rune-app/macos/mahcode-<version>-arm64.dmg
set -euo pipefail

exec "$(dirname "${BASH_SOURCE[0]}")/release-add-file.sh" "$@"
