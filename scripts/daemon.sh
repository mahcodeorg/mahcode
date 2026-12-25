#!/usr/bin/env bash
set -euo pipefail

# mahcode daemon management and installation script
# Usage: ./scripts/daemon.sh [build|deploy|start|stop|restart|status|install|uninstall|logs] [alias_name] [bin_dir]
#
# Examples:
#   ./scripts/daemon.sh build                # Build Web UI (npm) + binary & install (default command: mahcode, or BINARY_NAME from .env)
#   ./scripts/daemon.sh build mc             # Customize CLI shortcut alias to 'mc'
#   ./scripts/daemon.sh build mahc ~/.bin    # Customize alias name and target bin directory
#   ./scripts/daemon.sh deploy mc            # Build, install, link 'mc', reinstall + restart the service
#   ./scripts/daemon.sh start                # = mahcode server start (launchd / systemd --user)
#   ./scripts/daemon.sh stop                 # = mahcode server stop
#   ./scripts/daemon.sh restart              # = mahcode server restart
#   ./scripts/daemon.sh status               # = mahcode server status
#   ./scripts/daemon.sh logs -f              # = mahcode server logs -f
#
# Per-machine settings (MAHCODE_ALLOWED_ORIGINS, PORT, HOST, MAHCODE_DATA_DIR, ...)
# are read from the git-ignored `local.env` in the repo root when present
# (variables already set in the environment win). `mahcode server install`
# copies the daemon-relevant ones into ~/.config/mahcode/daemon.env so the
# service does not depend on this checkout.

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=scripts/local-env.sh
. "$PROJECT_ROOT/scripts/local-env.sh"
load_local_env "$PROJECT_ROOT"
CARGO_BIN="$HOME/.cargo/bin/mahcode"
PORT="${PORT:-4040}"
HOST="${HOST:-127.0.0.1}"

resolve_bin_dir() {
    local requested="${1:-}"
    if [[ -n "$requested" ]]; then
        echo "$requested"
        return 0
    fi
    if [[ -n "${BIN_DIR:-}" ]]; then
        echo "$BIN_DIR"
        return 0
    fi
    if [[ ":$PATH:" == *":$HOME/.local/bin:"* ]]; then
        echo "$HOME/.local/bin"
    elif [[ ":$PATH:" == *":$HOME/.bin:"* ]]; then
        echo "$HOME/.bin"
    elif [[ -d "$HOME/.local/bin" ]]; then
        echo "$HOME/.local/bin"
    elif [[ -d "$HOME/.bin" ]]; then
        echo "$HOME/.bin"
    else
        echo "$HOME/.local/bin"
    fi
}

setup_alias() {
    local alias_name="${1:-${BINARY_NAME:-${ALIAS_NAME:-mahcode}}}"
    local target_dir="${2:-${BIN_DIR:-}}"

    if [[ -z "$alias_name" || "$alias_name" == "none" ]]; then
        echo "==> Skipping shortcut alias creation (alias_name is 'none')."
        return 0
    fi

    local bin_dir
    bin_dir=$(resolve_bin_dir "$target_dir")
    local alias_path="$bin_dir/$alias_name"

    mkdir -p "$bin_dir"
    if [[ "$alias_path" == "$CARGO_BIN" ]]; then
        echo "==> Binary installed: $CARGO_BIN"
    else
        ln -sf "$CARGO_BIN" "$alias_path"
        echo "==> Created shortcut: $alias_path -> $CARGO_BIN"
    fi

    if [[ ":$PATH:" != *":$bin_dir:"* ]]; then
        echo "==> Notice: '$bin_dir' is not in your current PATH."
        echo "    Add it to your shell profile (~/.zshrc, ~/.bashrc):"
        echo "      export PATH=\"$bin_dir:\$PATH\""
    fi
}

build_frontend() {
    local frontend_dir="$PROJECT_ROOT/frontend"
    if [[ ! -f "$frontend_dir/package.json" ]]; then
        echo "==> Warning: $frontend_dir/package.json not found; skipping Web UI build."
        return 0
    fi
    if ! command -v npm > /dev/null 2>&1; then
        echo "==> Warning: npm is not installed; skipping Web UI build."
        echo "    The daemon will serve a 'Web UI bundle is not built' page at its root."
        return 0
    fi
    # Also when package-lock.json changed since the last install (a symlinked
    # node_modules belongs to another checkout, so it is left alone).
    local modules="$frontend_dir/node_modules"
    if [[ ! -d "$modules" ]] ||
        [[ ! -L "$modules" && "$frontend_dir/package-lock.json" -nt "$modules/.package-lock.json" ]]; then
        echo "==> Installing Web UI dependencies (npm ci)..."
        (cd "$frontend_dir" && npm ci)
    fi
    echo "==> Building Web UI bundle (frontend/dist)..."
    (cd "$frontend_dir" && npm run build)
}

build() {
    local alias_name="${1:-${BINARY_NAME:-${ALIAS_NAME:-mahcode}}}"
    local bin_dir="${2:-${BIN_DIR:-}}"

    # Optional cargo features, e.g. MAHCODE_FEATURES=browser (local.env).
    local feature_args=()
    if [ -n "${MAHCODE_FEATURES:-}" ]; then
        feature_args=(--features "$MAHCODE_FEATURES")
        echo "==> Optional modules: $MAHCODE_FEATURES"
    fi

    build_frontend
    echo "==> Building release binary..."
    cargo build --release -p mahcode-cli ${feature_args[@]+"${feature_args[@]}"} --manifest-path "$PROJECT_ROOT/Cargo.toml"
    # reload-all.sh sets this: it has no use for the debug binary.
    if [[ "${MAHCODE_SKIP_DEBUG_BUILD:-0}" != "1" ]]; then
        echo "==> Building debug binary (so target/debug/mahcode is also fresh)..."
        cargo build -p mahcode-cli ${feature_args[@]+"${feature_args[@]}"} --manifest-path "$PROJECT_ROOT/Cargo.toml"
    fi
    echo "==> Installing to $CARGO_BIN..."
    cargo install --path "$PROJECT_ROOT/crates/mahcode-cli" --locked --force ${feature_args[@]+"${feature_args[@]}"}
    sign_installed_binary
    # Bundle refresh also syncs the service definition and may reload it.
    if [[ "${MAHCODE_SKIP_AGENT_BUNDLE_REFRESH:-0}" != "1" ]]; then
        refresh_agent_bundle
    fi

    setup_alias "$alias_name" "$bin_dir"
    echo "==> Built and installed."
    echo "    A running service keeps the old binary until restarted:"
    echo "    ./scripts/daemon.sh deploy  (or: mahcode server restart)"
}

sign_installed_binary() {
    # Optional stable code signature for the installed binary. Under launchd,
    # macOS attributes privacy prompts (Automation, Files & Folders, ...) to
    # the mahcode binary itself; an ad-hoc signature changes on every build so
    # those grants would be lost. A stable identity keeps them across rebuilds.
    [[ "$(uname)" == "Darwin" && -n "${MAHCODE_CODESIGN_IDENTITY:-}" ]] || return 0
    local kc_flag=()
    if [[ -n "${MAHCODE_CODESIGN_KEYCHAIN:-}" && -f "$MAHCODE_CODESIGN_KEYCHAIN" ]]; then
        kc_flag=(--keychain "$MAHCODE_CODESIGN_KEYCHAIN")
        if [[ -f "$(dirname "$MAHCODE_CODESIGN_KEYCHAIN")/kc-pass" ]]; then
            security unlock-keychain -p "$(cat "$(dirname "$MAHCODE_CODESIGN_KEYCHAIN")/kc-pass")" "$MAHCODE_CODESIGN_KEYCHAIN" 2>/dev/null || true
        else
            security unlock-keychain -p "" "$MAHCODE_CODESIGN_KEYCHAIN" 2>/dev/null || true
        fi
    fi
    echo "==> Code-signing $CARGO_BIN with \"$MAHCODE_CODESIGN_IDENTITY\"..."
    codesign --force "${kc_flag[@]}" -s "$MAHCODE_CODESIGN_IDENTITY" "$CARGO_BIN"
}

refresh_agent_bundle() {
    # macOS: an installed service runs from ~/Library/Application Support/mahcode/
    # mahcode Agent.app (stable identity for Privacy & Security grants). `server
    # install` re-copies + re-signs it only when the binary changed.
    [[ "$(uname)" == "Darwin" && -f "$HOME/Library/LaunchAgents/dev.mahcode.daemon.plist" ]] || return 0
    echo "==> Refreshing the mahcode Agent.app bundle..."
    "$CARGO_BIN" server install
}

# Service control is delegated to the installed binary (`mahcode server ...`),
# which manages a launchd LaunchAgent (macOS) or a systemd user unit (Linux).
server() {
    if [[ ! -x "$CARGO_BIN" ]]; then
        echo "==> $CARGO_BIN not found; building first..."
        build
    fi
    "$CARGO_BIN" server "$@"
}

deploy() {
    local alias_name="${1:-${BINARY_NAME:-${ALIAS_NAME:-mahcode}}}"
    local bin_dir="${2:-${BIN_DIR:-}}"

    build "$alias_name" "$bin_dir"
    # Re-render the service definition (picks up binary path / env changes),
    # then restart so launchd/systemd runs the freshly installed binary.
    server install
    server restart

    local resolved_dir
    resolved_dir=$(resolve_bin_dir "$bin_dir")
    echo ""
    echo "=========================================================="
    echo "  mahcode daemon + TUI installation complete!"
    echo "=========================================================="
    echo "  Daemon:  http://$HOST:$PORT (mahcode server status)"
    echo "  Binary:  $CARGO_BIN"
    if [[ -n "$alias_name" && "$alias_name" != "none" ]]; then
        echo "  Command: $resolved_dir/$alias_name"
        echo ""
        echo "  Launch the TUI anytime by running:"
        echo "    $alias_name"
        echo "    (or: $alias_name tui)"
    else
        echo ""
        echo "  Launch the TUI anytime by running:"
        echo "    mahcode"
        echo "    (or: mahcode tui)"
    fi
    echo "=========================================================="
}

case "${1:-status}" in
    build)
        build "${2:-}" "${3:-}"
        ;;
    start|stop|restart|status|install|uninstall)
        server "$1"
        ;;
    logs)
        shift
        server logs "$@"
        ;;
    deploy)
        deploy "${2:-}" "${3:-}"
        ;;
    -h|--help|help)
        echo "mahcode daemon and installation manager"
        echo ""
        echo "Usage: $0 {build|deploy|start|stop|restart|status|install|uninstall|logs} [alias_name] [bin_dir]"
        echo ""
        echo "Commands:"
        echo "  deploy [alias] [bin_dir]  Build, install binary + shortcut, reinstall and restart the service"
        echo "  build  [alias] [bin_dir]  Build Web UI + binary, install binary + shortcut (service keeps old binary)"
        echo "  start|stop|restart|status Delegate to 'mahcode server <cmd>' (launchd / systemd --user service)"
        echo "  install|uninstall         (Re)write / remove the service definition"
        echo "  logs [-f] [-n N]          Show daemon logs"
        echo ""
        echo "Options / Environment variables:"
        echo "  alias_name   Custom CLI/TUI command name (default: 'mahcode'; override via BINARY_NAME in .env)"
        echo "  bin_dir      Custom installation directory (auto-detects ~/.local/bin or ~/.bin)"
        echo "  BINARY_NAME  Override command name (e.g. 'mc', 'mac', 'none')"
        echo "  MAHCODE_FEATURES  Optional modules to build in (comma-separated), e.g. 'browser'"
        echo "  PORT         Daemon HTTP port (default: 4040)"
        echo "  HOST         Daemon bind host (default: 127.0.0.1)"
        echo ""
        echo "Build/deploy read \$PROJECT_ROOT/local.env (git-ignored, see local.env.example); environment wins."
        echo "The service itself reads ~/.config/mahcode/daemon.env, which 'install' fills from"
        echo "process env > existing daemon.env > local.env."
        ;;
    *)
        echo "Usage: $0 {build|deploy|start|stop|restart|status|install|uninstall|logs} [alias_name] [bin_dir]"
        exit 1
        ;;
esac
