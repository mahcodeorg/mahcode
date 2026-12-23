#!/usr/bin/env bash
# Runs the workspace tests in CI and turns every failing test into a GitHub
# Actions error annotation, so failures are readable on the public run page
# without downloading logs.
set -uo pipefail

# Escaping for workflow commands: message data needs %, CR and LF encoded;
# property values (title=...) also ':' and ',', or Rust's `::` ends the command.
escape_data() {
    local s=$1
    s=${s//'%'/%25}
    s=${s//$'\r'/%0D}
    s=${s//$'\n'/%0A}
    printf '%s' "$s"
}

escape_property() {
    local s
    s=$(escape_data "$1")
    s=${s//:/%3A}
    s=${s//,/%2C}
    printf '%s' "$s"
}

log="$(mktemp)"
cargo test --workspace --no-fail-fast 2>&1 | tee "$log"
status=${PIPESTATUS[0]}

if [ "$status" -ne 0 ]; then
    grep -E '^test .* \.\.\. FAILED$' "$log" | sed -E 's/^test (.*) \.\.\. FAILED$/\1/' | sort -u |
        while IFS= read -r name; do
            msg="$(grep -A6 -F -e "---- ${name} stdout ----" "$log" | tail -n +2)"
            msg="${msg#$'\n'}"
            # Truncate before escaping so no %XX sequence is cut in half.
            printf '::error title=%s::%s\n' "$(escape_property "test failed: ${name}")" "$(escape_data "${msg:0:900}")"
        done
    grep -E '^error(\[|:)' "$log" | sort -u | head -20 |
        while IFS= read -r line; do
            printf '::error::%s\n' "$(escape_data "$line")"
        done
fi
exit "$status"
