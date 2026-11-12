#!/usr/bin/env bash
set -euo pipefail

# Deprecated alias for scripts/cloud-deploy.sh (kept for muscle memory).
# Builds/pushes the image and deploys both charts using settings from local.env.
# It no longer commits or pushes git changes.
#
# Usage: ./scripts/publish_and_deploy.sh [daemon|relay|all] [--no-build] [--dry-run]

exec "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/cloud-deploy.sh" "$@"
