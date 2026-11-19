# shellcheck shell=bash
# Shared loader for git-ignored per-machine config files (`.env` and `local.env`).
#
# Source this file, then call `load_local_env <project_root>`. Variables already
# present in the environment win over the files; `local.env` and `.env` win over
# script defaults. Sets LOCAL_ENV_LOADED to the loaded path(s).
# Override the file location with MAHCODE_LOCAL_ENV=/path/to/file.

_source_env_file_preserving_caller() {
    local _le_file="$1"
    [[ -f "$_le_file" ]] || return 1

    # Snapshot the caller's environment (bash 3.2 compatible: no assoc arrays),
    # source the file with auto-export, then restore any pre-set variable the
    # file overwrote so the environment takes precedence.
    local _le_names=() _le_values=() _le_name _le_i
    while IFS= read -r _le_name; do
        _le_names+=("$_le_name")
        _le_values+=("${!_le_name-}")
    done < <(compgen -e)

    set -a
    # shellcheck disable=SC1090
    . "$_le_file"
    set +a

    for _le_i in "${!_le_names[@]}"; do
        _le_name="${_le_names[$_le_i]}"
        if [[ "${!_le_name-}" != "${_le_values[$_le_i]}" ]]; then
            export "$_le_name=${_le_values[$_le_i]}" 2>/dev/null || true
        fi
    done
    return 0
}

load_local_env() {
    local _le_root="$1"
    LOCAL_ENV_LOADED=""
    if [[ -n "${MAHCODE_LOCAL_ENV:-}" ]]; then
        if _source_env_file_preserving_caller "$MAHCODE_LOCAL_ENV"; then
            LOCAL_ENV_LOADED="$MAHCODE_LOCAL_ENV"
        fi
        return 0
    fi
    if _source_env_file_preserving_caller "$_le_root/.env"; then
        LOCAL_ENV_LOADED="$_le_root/.env"
    fi
    if _source_env_file_preserving_caller "$_le_root/local.env"; then
        LOCAL_ENV_LOADED="${LOCAL_ENV_LOADED:+$LOCAL_ENV_LOADED:}$_le_root/local.env"
    fi
}
