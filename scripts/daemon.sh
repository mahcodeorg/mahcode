#!/usr/bin/env bash
set -euo pipefail

# mahcode daemon management script
# Usage: ./scripts/daemon.sh [build|start|stop|restart|status]

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$PROJECT_ROOT/target/release/mahcode"
DEBUG_BIN="$PROJECT_ROOT/target/debug/mahcode"
CARGO_BIN="$HOME/.cargo/bin/mahcode"
ALIAS_BIN="$HOME/.bin/mac"
PORT="${PORT:-4040}"
HOST="${HOST:-127.0.0.1}"
DATA_DIR="${MAHCODE_DATA_DIR:-$HOME/.local/share/mahcode}"
mkdir -p "$DATA_DIR"
PID_FILE="$DATA_DIR/mahcode-daemon.pid"
LOG_FILE="$DATA_DIR/mahcode-daemon.log"

build() {
    echo "==> Building release binary..."
    cargo build --release -p mahcode-cli --manifest-path "$PROJECT_ROOT/Cargo.toml"
    echo "==> Building debug binary (so target/debug/mahcode is also fresh)..."
    cargo build -p mahcode-cli --manifest-path "$PROJECT_ROOT/Cargo.toml"
    echo "==> Installing to $CARGO_BIN..."
    cargo install --path "$PROJECT_ROOT/crates/mahcode-cli" --locked --force
    echo "==> Creating alias $ALIAS_BIN -> $CARGO_BIN..."
    mkdir -p "$(dirname "$ALIAS_BIN")"
    ln -sf "$CARGO_BIN" "$ALIAS_BIN"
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
    # The installed binary may be exposed through the `mac` symlink.
    pgrep -f "(^|/)(mahcode|mac) serve --port $PORT([[:space:]]|$)" | head -n 1 || true
}

stop() {
    echo "==> Stopping any running mahcode daemon processes..."
    # Kill by pid file
    if [[ -f "$PID_FILE" ]]; then
        local pid
        pid=$(cat "$PID_FILE" 2>/dev/null || true)
        if [[ -n "$pid" ]]; then
            kill "$pid" 2>/dev/null || true
        fi
        rm -f "$PID_FILE"
    fi
    # Ensure any background serve instances on PORT are terminated
    pkill -f "mahcode serve.*$PORT" 2>/dev/null || true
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
        build
    fi

    echo "==> Starting mahcode daemon on http://$HOST:$PORT..."
    nohup "$BIN" serve --port "$PORT" --host "$HOST" > "$LOG_FILE" 2>&1 &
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
    start
}

deploy() {
    build
    stop
    start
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
        build
        ;;
    start)
        start
        ;;
    stop)
        stop
        ;;
    restart)
        restart
        ;;
    deploy)
        deploy
        ;;
    status)
        status
        ;;
    *)
        echo "Usage: $0 {build|start|stop|restart|deploy|status}"
        exit 1
        ;;
esac
