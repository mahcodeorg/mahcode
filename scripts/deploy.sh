#!/usr/bin/env bash
set -euo pipefail

# mahcode automated deploy script
#
# Builds release binary, installs `mahcode` into ~/.cargo/bin, creates your custom
# CLI / TUI shortcut alias, and starts/restarts the background daemon on port 4040.
#
# Usage:
#   ./scripts/deploy.sh [alias_name] [bin_dir]
#
# Examples:
#   ./scripts/deploy.sh             # Installs with default 'mac' shortcut alias
#   ./scripts/deploy.sh mc          # Uses 'mc' shortcut alias
#   ./scripts/deploy.sh mahc        # Uses 'mahc' shortcut alias
#   ./scripts/deploy.sh none        # Skips alias (uses cargo bin 'mahcode')
#   ./scripts/deploy.sh mc ~/.bin   # Explicit shortcut directory
#
# Environment variables:
#   ALIAS_NAME=mc ./scripts/deploy.sh
#   BIN_DIR=~/.local/bin ./scripts/deploy.sh
#   PORT=4040 ./scripts/deploy.sh

SOURCE="${BASH_SOURCE[0]}"
while [ -h "$SOURCE" ]; do
  DIR="$(cd -P "$(dirname "$SOURCE")" && pwd)"
  SOURCE="$(readlink "$SOURCE")"
  [[ $SOURCE != /* ]] && SOURCE="$DIR/$SOURCE"
done
SCRIPT_DIR="$(cd -P "$(dirname "$SOURCE")" && pwd)"

if [[ "${1:-}" =~ ^(-h|--help|help)$ ]]; then
    echo "mahcode automated deployer"
    echo ""
    echo "Usage: $0 [alias_name] [bin_dir]"
    echo ""
    echo "Arguments:"
    echo "  alias_name   Command name to launch TUI / CLI (default: 'mac', or 'mc', 'mahc', 'none')"
    echo "  bin_dir      Directory for the shortcut symlink (auto-detects ~/.local/bin or ~/.bin)"
    echo ""
    echo "Environment Variables:"
    echo "  ALIAS_NAME   Alternative to positional alias_name argument"
    echo "  BIN_DIR      Alternative to positional bin_dir argument"
    echo "  PORT         Daemon HTTP port (default: 4040)"
    echo "  HOST         Daemon bind host (default: 127.0.0.1)"
    exit 0
fi

exec "$SCRIPT_DIR/daemon.sh" deploy "$@"
