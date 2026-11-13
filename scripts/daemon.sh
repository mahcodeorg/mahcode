#!/usr/bin/env bash
set -euo pipefail

# mahcode daemon management and installation script
# Usage: ./scripts/daemon.sh [build|start|stop|restart|deploy|status] [alias_name] [bin_dir]
#
# Examples:
#   ./scripts/daemon.sh build                # Build Web UI (npm) + binary & install to ~/.cargo/bin/mahcode + ~/.local/bin/mac
#   ./scripts/daemon.sh build mc             # Customize CLI shortcut alias to 'mc'
#   ./scripts/daemon.sh build mahc ~/.bin    # Customize alias name and target bin directory
#   ./scripts/daemon.sh deploy mc            # Build, install, link 'mc', and restart daemon
#   ./scripts/daemon.sh start                # Start daemon in background
#   ./scripts/daemon.sh stop                 # Stop background daemon
#   ./scripts/daemon.sh restart              # Restart background daemon
#   ./scripts/daemon.sh status               # Show daemon process status & health
#
# Per-machine settings (MAHCODE_ALLOWED_ORIGINS, PORT, HOST, MAHCODE_DATA_DIR, ...)
# are read from the git-ignored `local.env` in the repo root when present.
# Variables already set in the environment win over the file.

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=scripts/local-env.sh
. "$PROJECT_ROOT/scripts/local-env.sh"
load_local_env "$PROJECT_ROOT"
BIN="$PROJECT_ROOT/target/release/mahcode"
DEBUG_BIN="$PROJECT_ROOT/target/debug/mahcode"
CARGO_BIN="$HOME/.cargo/bin/mahcode"
PORT="${PORT:-4040}"
HOST="${HOST:-127.0.0.1}"
DATA_DIR="${MAHCODE_DATA_DIR:-$HOME/.local/share/mahcode}"
mkdir -p "$DATA_DIR"
PID_FILE="$DATA_DIR/mahcode-daemon.pid"
LOG_FILE="$DATA_DIR/mahcode-daemon.log"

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
    local alias_name="${1:-${ALIAS_NAME:-mac}}"
    local target_dir="${2:-${BIN_DIR:-}}"

    if [[ -z "$alias_name" || "$alias_name" == "none" ]]; then
        echo "==> Skipping shortcut alias creation (alias_name is 'none')."
        return 0
    fi

    local bin_dir
    bin_dir=$(resolve_bin_dir "$target_dir")
    local alias_path="$bin_dir/$alias_name"

    mkdir -p "$bin_dir"
    ln -sf "$CARGO_BIN" "$alias_path"
    echo "==> Created shortcut: $alias_path -> $CARGO_BIN"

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
    if [[ ! -d "$frontend_dir/node_modules" ]]; then
        echo "==> Installing Web UI dependencies (npm ci)..."
        (cd "$frontend_dir" && npm ci)
    fi
    echo "==> Building Web UI bundle (frontend/dist)..."
    (cd "$frontend_dir" && npm run build)
}

build() {
    local alias_name="${1:-${ALIAS_NAME:-mac}}"
    local bin_dir="${2:-${BIN_DIR:-}}"

    build_frontend
    echo "==> Building release binary..."
    cargo build --release -p mahcode-cli --manifest-path "$PROJECT_ROOT/Cargo.toml"
    echo "==> Building debug binary (so target/debug/mahcode is also fresh)..."
    cargo build -p mahcode-cli --manifest-path "$PROJECT_ROOT/Cargo.toml"
    echo "==> Installing to $CARGO_BIN..."
    cargo install --path "$PROJECT_ROOT/crates/mahcode-cli" --locked --force

    setup_alias "$alias_name" "$bin_dir"
    echo "==> Built and installed."
}

get_pid() {
    if [[ -f "$PID_FILE" ]]; then
        local pid
        pid=$(cat "$PID_FILE" 2>/dev/null || true)
        if [[ -n "$pid" ]] && ps -p "$pid" > /dev/null 2>&1; then
            echo "$pid"
            return 0
        fi
    fi
    # Match any process serving on the daemon port
    pgrep -f "serve --port $PORT([[:space:]]|$)" | head -n 1 || true
}

stop() {
    echo "==> Stopping any running mahcode daemon processes..."
    if [[ -f "$PID_FILE" ]]; then
        local pid
        pid=$(cat "$PID_FILE" 2>/dev/null || true)
        if [[ -n "$pid" ]]; then
            kill "$pid" 2>/dev/null || true
        fi
        rm -f "$PID_FILE"
    fi
    pkill -f "serve --port $PORT([[:space:]]|$)" 2>/dev/null || true
    sleep 0.5
    echo "==> Daemon stopped."
}

start() {
    local pid
    pid=$(get_pid)
    if [[ -n "$pid" ]]; then
        echo "==> Daemon is already running (PID $pid) on http://$HOST:$PORT"
        return 0
    fi

    if [[ ! -f "$BIN" ]]; then
        build "${1:-mac}" "${2:-}"
    fi

    # macOS attributes privacy prompts ("X would like to control this Mac") to
    # the app that launched a process. A daemon started from an agent shell
    # (Claude Code, mahcode tools) would make every tool it runs prompt on
    # behalf of that agent. Hand the start over to the user's terminal app,
    # which already holds the permissions, and wait for it to come up.
    if [[ "$(uname)" == "Darwin" && -z "${MAHCODE_DAEMON_DIRECT:-}" \
          && ( -n "${CLAUDECODE:-}" || -n "${MAHCODE_TOOL_PROCESS:-}" ) ]]; then
        local terminal_app="${MAHCODE_LAUNCH_TERMINAL:-Ghostty}"
        echo "==> Agent shell detected; starting the daemon via $terminal_app so macOS permissions stay with it."
        open -na "$terminal_app" --args -e /bin/bash -lc \
            "cd '$PROJECT_ROOT' && MAHCODE_DAEMON_DIRECT=1 ./scripts/daemon.sh start; sleep 3"
        for _ in {1..100}; do
            pid=$(get_pid)
            if [[ -n "$pid" ]] && curl -s "http://$HOST:$PORT/api/health" > /dev/null 2>&1; then
                echo "==> Daemon started via $terminal_app (PID $pid) on http://$HOST:$PORT"
                return 0
            fi
            sleep 0.2
        done
        echo "==> Daemon did not come up via $terminal_app within 20s; run './scripts/daemon.sh start' in your terminal." >&2
        return 1
    fi

    if [[ -n "$LOCAL_ENV_LOADED" ]]; then
        echo "==> Loaded local config: $LOCAL_ENV_LOADED"
    else
        echo "==> No local config file (see local.env.example); using environment/defaults."
    fi
    echo "==> Starting mahcode daemon on http://$HOST:$PORT..."
    # Detach into its own session (setsid via perl, available on macOS) so
    # closing or quitting the terminal that started it cannot take it down.
    nohup perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV or die' \
        "$BIN" serve --port "$PORT" --host "$HOST" > "$LOG_FILE" 2>&1 < /dev/null &
    disown 2>/dev/null || true
    local new_pid=$!
    echo "$new_pid" > "$PID_FILE"

    # Wait for daemon to become healthy
    local healthy=0
    for _ in {1..30}; do
        if curl -s "http://$HOST:$PORT/api/health" > /dev/null 2>&1; then
            healthy=1
            break
        fi
        sleep 0.1
    done

    if [[ "$healthy" -eq 1 ]]; then
        echo "==> Daemon successfully started (PID $new_pid) on http://$HOST:$PORT"
    else
        echo "==> Warning: Daemon started (PID $new_pid) but health check didn't respond within 3s. Check $LOG_FILE"
    fi
}

restart() {
    stop
    start "${1:-mac}" "${2:-}"
}

deploy() {
    local alias_name="${1:-${ALIAS_NAME:-mac}}"
    local bin_dir="${2:-${BIN_DIR:-}}"

    build "$alias_name" "$bin_dir"
    stop
    start "$alias_name" "$bin_dir"

    local resolved_dir
    resolved_dir=$(resolve_bin_dir "$bin_dir")
    echo ""
    echo "=========================================================="
    echo "  mahcode daemon + TUI installation complete!"
    echo "=========================================================="
    echo "  Daemon:  http://$HOST:$PORT (PID $(get_pid))"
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

status() {
    local pid
    pid=$(get_pid)
    if [[ -n "$pid" ]]; then
        echo "==> Daemon is RUNNING (PID $pid) on http://$HOST:$PORT"
        curl -s "http://$HOST:$PORT/api/projects" 2>/dev/null | jq . || true
    else
        echo "==> Daemon is STOPPED"
    fi
}

case "${1:-status}" in
    build)
        build "${2:-}" "${3:-}"
        ;;
    start)
        start "${2:-}" "${3:-}"
        ;;
    stop)
        stop
        ;;
    restart)
        restart "${2:-}" "${3:-}"
        ;;
    deploy)
        deploy "${2:-}" "${3:-}"
        ;;
    status)
        status
        ;;
    -h|--help|help)
        echo "mahcode daemon and installation manager"
        echo ""
        echo "Usage: $0 {build|start|stop|restart|deploy|status} [alias_name] [bin_dir]"
        echo ""
        echo "Commands:"
        echo "  deploy [alias] [bin_dir]  Build, install binary, setup shortcut, restart daemon"
        echo "  build  [alias] [bin_dir]  Build Web UI + binary, install binary + shortcut without restarting daemon"
        echo "  start                     Start background daemon if not already running"
        echo "  stop                      Stop background daemon"
        echo "  restart                   Restart background daemon"
        echo "  status                    Check status and health of the daemon"
        echo ""
        echo "Options / Environment variables:"
        echo "  alias_name   Custom CLI/TUI shortcut name (default: 'mac', or 'mc', 'mahc', 'none')"
        echo "  bin_dir      Custom installation directory (auto-detects ~/.local/bin or ~/.bin)"
        echo "  PORT         Daemon HTTP port (default: 4040)"
        echo "  HOST         Daemon bind host (default: 127.0.0.1)"
        echo ""
        echo "Settings are also read from \$PROJECT_ROOT/local.env (git-ignored, see local.env.example);"
        echo "variables already set in the environment take precedence."
        ;;
    *)
        echo "Usage: $0 {build|start|stop|restart|deploy|status} [alias_name] [bin_dir]"
        exit 1
        ;;
esac
