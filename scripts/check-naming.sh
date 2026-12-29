#!/bin/sh
# check-naming.sh — guard against borrowed product names in mahcode's own vocabulary.
#
# mahcode's own types, fields, columns, functions, modules, test names and
# comments must never be named after another agent product. OpenCode is only
# two things to mahcode:
#   1. a provider        (`opencode-go` / `opencode-free`, quota API, x-opencode-* headers)
#   2. an interop target (`.opencode/agents`, `opencode.json[c]` MCP config, …)
#
# Every other `opencode` / `OpenCode` occurrence is a bug. See AGENTS.md §3E.
#
# Exit 0 when clean, 1 with the offending `file:line` list otherwise.

set -u

cd "$(dirname "$0")/.." || exit 1

# --- Files allowed to mention OpenCode anywhere (provider / interop surface) ---
allowed_file() {
    case "$1" in
        ./crates/mahcode-provider/src/openai.rs|\
        ./crates/mahcode-provider/src/openai_tests.rs|\
        ./crates/mahcode-provider/src/model_catalog.rs|\
        ./crates/mahcode-provider/src/model_catalog_tests.rs|\
        ./crates/mahcode-provider/src/model_registry.rs|\
        ./crates/mahcode-provider/src/model_registry_tests.rs|\
        ./crates/mahcode-provider/src/types.rs|\
        ./crates/mahcode-server/src/opencode_quota.rs|\
        ./crates/mahcode-server/src/opencode_quota_tests.rs|\
        ./crates/mahcode-server/src/db_charges.rs|\
        ./crates/mahcode-server/src/charges_observer.rs|\
        ./crates/mahcode-server/src/db_migrations.rs|\
        ./crates/mahcode-server/src/db_migration_tests.rs|\
        ./crates/mahcode-agent/src/discovery.rs|\
        ./crates/mahcode-agent/src/agent_registry.rs|\
        ./crates/mahcode-agent/src/agent_registry_tests.rs|\
        ./crates/mahcode-agent/src/subagent_tests.rs|\
        ./crates/mahcode-agent/src/subagent_external_tests.rs|\
        ./crates/mahcode-server/src/mcp_client/config.rs|\
        ./crates/mahcode-server/src/mcp_client/config_tests.rs|\
        ./crates/mahcode-agent/skills/agent-authoring/SKILL.md|\
        ./docs/mcp-interoperability.md|\
        ./frontend/src/components/ui/OpenCodeIcon.tsx|\
        ./frontend/src/components/session/overview/QuotaSection.tsx|\
        ./frontend/src/components/session/TelemetryPanel.test.tsx|\
        ./frontend/src/session/quotaModel.ts|\
        ./frontend/src/session/quotaModel.test.ts|\
        ./frontend/src/session/useQuota.ts|\
        ./frontend/src/session/useQuota.test.ts|\
        ./scripts/check-naming.sh)
            return 0 ;;
    esac
    return 1
}

# --- Line patterns that are legitimate anywhere (provider ids, interop paths) ---
ALLOWED_LINE_PATTERNS='opencode-go|opencode-free|opencode_go|OpenCodeGo|OpenCodeQuota|opencode_quota|x-opencode-|OpenCodeUsage|opencode\.jsonc?|\.opencode\b|~/\.config/opencode|XDG_CONFIG_HOME/opencode|OPENCODE_[A-Z_]+|opencode\.ai|opencode/|OpenCode Go|OpenCode Zen|OpenCode Free|OpenCode CLI|OpenCode MCP|opencode-chromium|opencode_session_id|"opencode"|check-naming\.sh|with_opencode_compatibility|OpenCode catalog|OpenCode free|cli://opencode|opencode_ids|opencode id|OpenCode profile|\(OpenCode\)|mcp__opencode__|'opencode'|\*\*OpenCode:\*\*|Codex, OpenCode'

hits=$(
    grep -rniI 'opencode' . \
        --exclude-dir=target \
        --exclude-dir=node_modules \
        --exclude-dir=.git \
        --exclude-dir=.tmp \
        --exclude-dir=dist \
        --exclude-dir=android \
        --exclude=STATE.md \
        2>/dev/null |
    while IFS= read -r line; do
        file=${line%%:*}
        allowed_file "$file" && continue
        printf '%s\n' "$line"
    done |
    grep -Ev "$ALLOWED_LINE_PATTERNS"
)

if [ -n "$hits" ]; then
    echo "check-naming: borrowed product name found outside the provider/interop allowlist."
    echo "mahcode's own symbols, tests and comments must not be named after another agent product (AGENTS.md §3E)."
    echo
    printf '%s\n' "$hits"
    exit 1
fi

echo "check-naming: clean."
exit 0
