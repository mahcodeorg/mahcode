#!/usr/bin/env bash
# Smoke test of a built mahcode binary, used by the release workflow on Linux,
# macOS and Windows (Git Bash): `--version` names the expected version, and a
# server with a throwaway data folder answers /api/health with it.
#
# Usage: scripts/smoke-server.sh <mahcode binary> <version> [port]
# SMOKE_DIR keeps the data in that folder instead of a throwaway one.
set -euo pipefail

[[ $# -ge 2 ]] || { echo "usage: $0 <binary> <version> [port]" >&2; exit 2; }
binary="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
version="$2"
port="${3:-4599}"

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ -n "${SMOKE_DIR:-}" ]]; then
    work="$SMOKE_DIR"
    mkdir -p "$work"
else
    mkdir -p "$root/.tmp"
    work="$(mktemp -d "$root/.tmp/smoke.XXXXXX")"
fi
pid=""
cleanup() {
    if [[ -n "$pid" ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    [[ -z "${SMOKE_DIR:-}" ]] || return 0
    # Windows may hold the files a moment longer than the process.
    rm -rf "$work" 2>/dev/null || { sleep 2; rm -rf "$work" || true; }
}
trap cleanup EXIT

# Nothing of the machine's own mahcode is read or written.
export MAHCODE_DATA_DIR="$work/data"
export XDG_CONFIG_HOME="$work/config"
export MAHCODE_UPDATE_CHECK=0

said="$("$binary" --version)"
echo "--version: $said"
[[ " $said " == *" $version "* ]] || { echo "error: expected version $version" >&2; exit 1; }

if curl -fsS -m 2 "http://127.0.0.1:$port/api/health" >/dev/null 2>&1; then
    echo "error: something already answers on port $port" >&2
    exit 1
fi

"$binary" serve --host 127.0.0.1 --port "$port" >"$work/server.log" 2>&1 &
pid=$!

health=""
for _ in $(seq 1 120); do
    health="$(curl -fsS -m 2 "http://127.0.0.1:$port/api/health" 2>/dev/null || true)"
    [[ -n "$health" ]] && break
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.5
done

if [[ "$health" != *'"status":"ok"'* || "$health" != *"\"version\":\"$version\""* ]]; then
    echo "error: /api/health did not answer as expected: '$health'" >&2
    echo "--- server output" >&2
    tail -n 50 "$work/server.log" >&2
    exit 1
fi
echo "/api/health: $health"
