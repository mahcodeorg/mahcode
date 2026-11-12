# shellcheck shell=bash
# Shared loader for the git-ignored per-machine config file `local.env`.
#
# Source this file, then call `load_local_env <project_root>`. Variables already
# present in the environment win over the file; the file wins over script
# defaults. Sets LOCAL_ENV_LOADED to the loaded path (empty when none).
# Override the file location with MAHCODE_LOCAL_ENV=/path/to/file.

load_local_env() {
    local _le_file="${MAHCODE_LOCAL_ENV:-$1/local.env}"
    LOCAL_ENV_LOADED=""
    [[ -f "$_le_file" ]] || return 0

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
    LOCAL_ENV_LOADED="$_le_file"
}
