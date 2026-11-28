#!/usr/bin/env bash
# Runs the workspace tests in CI and turns every failing test into a GitHub
# Actions error annotation, so failures are readable on the public run page
# without downloading logs.
set -uo pipefail

log="$(mktemp)"
cargo test --workspace --no-fail-fast 2>&1 | tee "$log"
status=${PIPESTATUS[0]}

if [ "$status" -ne 0 ]; then
    grep -E '^test .* \.\.\. FAILED$' "$log" | sed -E 's/^test (.*) \.\.\. FAILED$/\1/' | sort -u |
        while read -r name; do
            msg="$(grep -A6 -F "---- ${name} stdout ----" "$log" | tail -n +2 | tr '\n' ' ' | cut -c1-900)"
            echo "::error title=test failed: ${name}::${msg}"
        done
    grep -E '^error(\[|:)' "$log" | sort -u | head -20 | sed 's/^/::error::/'
fi
exit "$status"
