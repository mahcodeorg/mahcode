#!/usr/bin/env bash
set -euo pipefail

# Manage unified versioning for mahcode from root VERSION and BUILD_NUMBER.
#
# Usage:
#   ./scripts/version.sh sync
#   ./scripts/version.sh check
#   ./scripts/version.sh bump [minor|patch|major|current]   (default: minor)
#   ./scripts/version.sh --help

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION_FILE="$PROJECT_ROOT/VERSION"
BUILD_FILE="$PROJECT_ROOT/BUILD_NUMBER"

CARGO_TOML="$PROJECT_ROOT/Cargo.toml"
CARGO_LOCK="$PROJECT_ROOT/Cargo.lock"
LINUX_CARGO_TOML="$PROJECT_ROOT/linux/Cargo.toml"
FRONTEND_PKG="$PROJECT_ROOT/frontend/package.json"
FRONTEND_LOCK="$PROJECT_ROOT/frontend/package-lock.json"
WEBSITE_PKG="$PROJECT_ROOT/website/package.json"
WEBSITE_LOCK="$PROJECT_ROOT/website/package-lock.json"
ANDROID_GRADLE="$PROJECT_ROOT/frontend/android/app/build.gradle"
IOS_PBXPROJ="$PROJECT_ROOT/frontend/ios/App/App.xcodeproj/project.pbxproj"
RUNE_APP_CARGO_TOML="$PROJECT_ROOT/rune-app/Cargo.toml"
RUNE_APP_CARGO_LOCK="$PROJECT_ROOT/rune-app/Cargo.lock"
RUNE_APP_MANIFEST="$PROJECT_ROOT/rune-app/AndroidManifest.xml"

usage() {
    cat <<'EOF'
Usage: scripts/version.sh <command> [args]

Commands:
  sync                   Sync VERSION and BUILD_NUMBER into all project manifests
  check                  Verify all project manifests match VERSION and BUILD_NUMBER
  bump [minor|patch|major|current]
                         Increment VERSION (default: minor) and BUILD_NUMBER (+1), then sync.
                         "current" keeps VERSION: it was already raised for the next release
  -h, --help             Show this help message
EOF
}

read_version() {
    [[ -f "$VERSION_FILE" ]] || { echo "error: missing $VERSION_FILE" >&2; exit 1; }
    local v
    v="$(tr -d '[:space:]' < "$VERSION_FILE")"
    if [[ ! "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
        echo "error: invalid semver in VERSION: '$v' (expected X.Y.Z)" >&2
        exit 1
    fi
    printf '%s' "$v"
}

read_build() {
    [[ -f "$BUILD_FILE" ]] || { echo "error: missing $BUILD_FILE" >&2; exit 1; }
    local b
    b="$(tr -d '[:space:]' < "$BUILD_FILE")"
    if [[ ! "$b" =~ ^[0-9]+$ ]] || [[ "$b" -lt 1 ]]; then
        echo "error: invalid BUILD_NUMBER: '$b' (expected positive integer)" >&2
        exit 1
    fi
    printf '%s' "$b"
}

# Portable in-place file replacement via awk (avoids BSD vs GNU sed -i differences).
rewrite_file() {
    local target="$1"
    local tmp
    tmp="$(mktemp "${target}.XXXXXX")"
    cat > "$tmp"
    mv "$tmp" "$target"
}

sync_cargo_toml() {
    local ver="$1"
    awk -v ver="$ver" '
        /^\[workspace\.package\]/ { in_wp=1; print; next }
        /^\[/ { in_wp=0; print; next }
        in_wp && /^version[[:space:]]*=/ {
            print "version = \"" ver "\""
            next
        }
        { print }
    ' "$CARGO_TOML" | rewrite_file "$CARGO_TOML"
}

sync_linux_cargo_toml() {
    local ver="$1"
    [[ -f "$LINUX_CARGO_TOML" ]] || return 0
    awk -v ver="$ver" '
        /^\[package\]/ { in_pkg=1; print; next }
        /^\[/ { in_pkg=0; print; next }
        in_pkg && /^version[[:space:]]*=/ {
            print "version = \"" ver "\""
            next
        }
        { print }
    ' "$LINUX_CARGO_TOML" | rewrite_file "$LINUX_CARGO_TOML"
}

sync_package_json() {
    local file="$1"
    local ver="$2"
    awk -v ver="$ver" '
        !done && /^[[:space:]]*"version":[[:space:]]*"[^"]*"/ {
            sub(/"version":[[:space:]]*"[^"]*"/, "\"version\": \"" ver "\"")
            done=1
        }
        { print }
    ' "$file" | rewrite_file "$file"
}

sync_package_lock() {
    local file="$1"
    local ver="$2"
    awk -v ver="$ver" '
        !top_done && /^  "version":[[:space:]]*"[^"]*"/ {
            sub(/"version":[[:space:]]*"[^"]*"/, "\"version\": \"" ver "\"")
            top_done=1
        }
        /^    "": \{/ { in_root_pkg=1 }
        in_root_pkg && /^      "version":[[:space:]]*"[^"]*"/ {
            sub(/"version":[[:space:]]*"[^"]*"/, "\"version\": \"" ver "\"")
            in_root_pkg=0
        }
        { print }
    ' "$file" | rewrite_file "$file"
}

sync_android_gradle() {
    local ver="$1"
    local build="$2"
    awk -v ver="$ver" -v build="$build" '
        /^[[:space:]]*versionCode[[:space:]]+[0-9]+/ {
            sub(/versionCode[[:space:]]+[0-9]+/, "versionCode " build)
        }
        /^[[:space:]]*versionName[[:space:]]+"[^"]*"/ {
            sub(/versionName[[:space:]]+"[^"]*"/, "versionName \"" ver "\"")
        }
        { print }
    ' "$ANDROID_GRADLE" | rewrite_file "$ANDROID_GRADLE"
}

sync_ios_pbxproj() {
    local ver="$1"
    local build="$2"
    awk -v ver="$ver" -v build="$build" '
        /MARKETING_VERSION = [^;]+;/ {
            gsub(/MARKETING_VERSION = [^;]+;/, "MARKETING_VERSION = " ver ";")
        }
        /CURRENT_PROJECT_VERSION = [^;]+;/ {
            gsub(/CURRENT_PROJECT_VERSION = [^;]+;/, "CURRENT_PROJECT_VERSION = " build ";")
        }
        { print }
    ' "$IOS_PBXPROJ" | rewrite_file "$IOS_PBXPROJ"
}

# The native app has its own workspace. Its lock file is edited here: `cargo metadata` would
# have to fetch the UI framework from the network first.
sync_rune_app() {
    local ver="$1"
    local build="$2"
    [[ -f "$RUNE_APP_CARGO_TOML" ]] || return 0
    awk -v ver="$ver" '
        /^\[package\]/ { in_pkg=1; print; next }
        /^\[/ { in_pkg=0; print; next }
        in_pkg && /^version[[:space:]]*=/ {
            print "version = \"" ver "\""
            next
        }
        { print }
    ' "$RUNE_APP_CARGO_TOML" | rewrite_file "$RUNE_APP_CARGO_TOML"
    awk -v ver="$ver" '
        own && /^version = / { $0 = "version = \"" ver "\""; own=0 }
        /^name = / { own = ($0 == "name = \"mahcode-app\"") }
        { print }
    ' "$RUNE_APP_CARGO_LOCK" | rewrite_file "$RUNE_APP_CARGO_LOCK"
    awk -v ver="$ver" -v build="$build" '
        { sub(/android:versionCode="[^"]*"/, "android:versionCode=\"" build "\"") }
        { sub(/android:versionName="[^"]*"/, "android:versionName=\"" ver "\"") }
        { print }
    ' "$RUNE_APP_MANIFEST" | rewrite_file "$RUNE_APP_MANIFEST"
}

cmd_sync() {
    local ver build
    ver="$(read_version)"
    build="$(read_build)"

    sync_cargo_toml "$ver"
    sync_linux_cargo_toml "$ver"
    sync_package_json "$FRONTEND_PKG" "$ver"
    sync_package_lock "$FRONTEND_LOCK" "$ver"
    sync_package_json "$WEBSITE_PKG" "$ver"
    sync_package_lock "$WEBSITE_LOCK" "$ver"
    sync_android_gradle "$ver" "$build"
    sync_ios_pbxproj "$ver" "$build"
    sync_rune_app "$ver" "$build"

    if command -v cargo >/dev/null 2>&1; then
        (cd "$PROJECT_ROOT" && cargo metadata --format-version 1 >/dev/null)
        if [[ -f "$LINUX_CARGO_TOML" ]]; then
            (cd "$PROJECT_ROOT/linux" && cargo metadata --format-version 1 >/dev/null)
        fi
    fi

    echo "Synced version $ver (build $build)"
}

check_cargo_toml() {
    local ver="$1"
    local actual
    actual="$(awk '
        /^\[workspace\.package\]/ { in_wp=1; next }
        /^\[/ { in_wp=0; next }
        in_wp && /^version[[:space:]]*=/ {
            gsub(/.*=[[:space:]]*"|".*/, "")
            print
            exit
        }
    ' "$CARGO_TOML")"
    if [[ "$actual" != "$ver" ]]; then
        echo "OUT OF SYNC: Cargo.toml [workspace.package] version is '$actual' (expected '$ver')" >&2
        return 1
    fi

    local crate_toml bad=0
    for crate_toml in "$PROJECT_ROOT"/crates/*/Cargo.toml; do
        if ! grep -qE '^version\.workspace[[:space:]]*=[[:space:]]*true' "$crate_toml"; then
            local cv
            cv="$(awk -F'"' '/^version[[:space:]]*=/ { print $2; exit }' "$crate_toml")"
            if [[ "$cv" != "$ver" ]]; then
                echo "OUT OF SYNC: ${crate_toml#"$PROJECT_ROOT/"} version is '$cv' (expected workspace=true or '$ver')" >&2
                bad=1
            fi
        fi
    done
    return "$bad"
}

check_linux_cargo_toml() {
    local ver="$1"
    [[ -f "$LINUX_CARGO_TOML" ]] || return 0
    local lv
    lv="$(awk '
        /^\[package\]/ { in_pkg=1; next }
        /^\[/ { in_pkg=0; next }
        in_pkg && /^version[[:space:]]*=/ {
            gsub(/.*=[[:space:]]*"|".*/, "")
            print
            exit
        }
    ' "$LINUX_CARGO_TOML")"
    if [[ "$lv" != "$ver" ]]; then
        echo "OUT OF SYNC: linux/Cargo.toml version is '$lv' (expected '$ver')" >&2
        return 1
    fi
}

check_cargo_lock() {
    local ver="$1"
    [[ -f "$CARGO_LOCK" ]] || return 0
    local mismatches
    mismatches="$(awk -v ver="$ver" '
        /^name = "mahcode-/ {
            pkg=$3; gsub(/"/, "", pkg)
            getline
            if ($1 == "version" && $2 == "=") {
                actual=$3; gsub(/"/, "", actual)
                if (actual != ver) {
                    print pkg ":" actual
                }
            }
        }
    ' "$CARGO_LOCK")"
    if [[ -n "$mismatches" ]]; then
        while IFS= read -r item; do
            echo "OUT OF SYNC: Cargo.lock ${item%%:*} is '${item#*:}' (expected '$ver')" >&2
        done <<< "$mismatches"
        return 1
    fi
}

check_package_json() {
    local file="$1"
    local ver="$2"
    local actual
    actual="$(sed -nE 's/^[[:space:]]*"version":[[:space:]]*"([^"]*)".*/\1/p' "$file" | head -n 1)"
    if [[ "$actual" != "$ver" ]]; then
        echo "OUT OF SYNC: ${file#"$PROJECT_ROOT/"} version is '$actual' (expected '$ver')" >&2
        return 1
    fi
}

check_package_lock() {
    local file="$1"
    local ver="$2"
    local bad=0
    local top root_pkg
    top="$(awk '/^  "version":[[:space:]]*"/ { gsub(/.*:[[:space:]]*"|".*/, ""); print; exit }' "$file")"
    root_pkg="$(awk '
        /^    "": \{/ { in_root=1; next }
        in_root && /^      "version":[[:space:]]*"/ { gsub(/.*:[[:space:]]*"|".*/, ""); print; exit }
    ' "$file")"
    if [[ "$top" != "$ver" ]]; then
        echo "OUT OF SYNC: ${file#"$PROJECT_ROOT/"} top-level version is '$top' (expected '$ver')" >&2
        bad=1
    fi
    if [[ "$root_pkg" != "$ver" ]]; then
        echo "OUT OF SYNC: ${file#"$PROJECT_ROOT/"} packages[\"\"].version is '$root_pkg' (expected '$ver')" >&2
        bad=1
    fi

    return "$bad"
}

check_android_gradle() {
    local ver="$1"
    local build="$2"
    local bad=0
    local actual_code actual_name
    actual_code="$(sed -nE 's/^[[:space:]]*versionCode[[:space:]]+([0-9]+).*/\1/p' "$ANDROID_GRADLE" | head -n 1)"
    actual_name="$(sed -nE 's/^[[:space:]]*versionName[[:space:]]+"([^"]*)".*/\1/p' "$ANDROID_GRADLE" | head -n 1)"
    if [[ "$actual_code" != "$build" ]]; then
        echo "OUT OF SYNC: frontend/android/app/build.gradle versionCode is '$actual_code' (expected '$build')" >&2
        bad=1
    fi
    if [[ "$actual_name" != "$ver" ]]; then
        echo "OUT OF SYNC: frontend/android/app/build.gradle versionName is '$actual_name' (expected '$ver')" >&2
        bad=1
    fi

    return "$bad"
}

check_ios_pbxproj() {
    local ver="$1"
    local build="$2"
    local bad=0
    local line
    while IFS= read -r line; do
        local val
        val="$(printf '%s' "$line" | sed -E 's/.*MARKETING_VERSION = ([^;]+);.*/\1/' | tr -d '[:space:]')"
        if [[ "$val" != "$ver" ]]; then
            echo "OUT OF SYNC: project.pbxproj MARKETING_VERSION is '$val' (expected '$ver')" >&2
            bad=1
        fi
    done < <(grep 'MARKETING_VERSION =' "$IOS_PBXPROJ")

    while IFS= read -r line; do
        local val
        val="$(printf '%s' "$line" | sed -E 's/.*CURRENT_PROJECT_VERSION = ([^;]+);.*/\1/' | tr -d '[:space:]')"
        if [[ "$val" != "$build" ]]; then
            echo "OUT OF SYNC: project.pbxproj CURRENT_PROJECT_VERSION is '$val' (expected '$build')" >&2
            bad=1
        fi
    done < <(grep 'CURRENT_PROJECT_VERSION =' "$IOS_PBXPROJ")

    return "$bad"
}

check_rune_app() {
    local ver="$1"
    local build="$2"
    local bad=0
    local toml lock code name
    [[ -f "$RUNE_APP_CARGO_TOML" ]] || return 0
    toml="$(awk '
        /^\[package\]/ { in_pkg=1; next }
        /^\[/ { in_pkg=0; next }
        in_pkg && /^version[[:space:]]*=/ {
            gsub(/.*=[[:space:]]*"|".*/, "")
            print
            exit
        }
    ' "$RUNE_APP_CARGO_TOML")"
    lock="$(awk '
        own && /^version = / { gsub(/.*=[[:space:]]*"|".*/, ""); print; exit }
        /^name = / { own = ($0 == "name = \"mahcode-app\"") }
    ' "$RUNE_APP_CARGO_LOCK")"
    code="$(sed -nE 's/.*android:versionCode="([^"]*)".*/\1/p' "$RUNE_APP_MANIFEST" | head -n 1)"
    name="$(sed -nE 's/.*android:versionName="([^"]*)".*/\1/p' "$RUNE_APP_MANIFEST" | head -n 1)"
    if [[ "$toml" != "$ver" ]]; then
        echo "OUT OF SYNC: rune-app/Cargo.toml version is '$toml' (expected '$ver')" >&2
        bad=1
    fi
    if [[ "$lock" != "$ver" ]]; then
        echo "OUT OF SYNC: rune-app/Cargo.lock mahcode-app is '$lock' (expected '$ver')" >&2
        bad=1
    fi
    if [[ "$code" != "$build" ]]; then
        echo "OUT OF SYNC: rune-app/AndroidManifest.xml versionCode is '$code' (expected '$build')" >&2
        bad=1
    fi
    if [[ "$name" != "$ver" ]]; then
        echo "OUT OF SYNC: rune-app/AndroidManifest.xml versionName is '$name' (expected '$ver')" >&2
        bad=1
    fi

    return "$bad"
}

cmd_check() {
    local ver build failed=0
    ver="$(read_version)"
    build="$(read_build)"

    check_cargo_toml "$ver" || failed=1
    check_linux_cargo_toml "$ver" || failed=1
    check_cargo_lock "$ver" || failed=1
    check_package_json "$FRONTEND_PKG" "$ver" || failed=1
    check_package_lock "$FRONTEND_LOCK" "$ver" || failed=1
    check_package_json "$WEBSITE_PKG" "$ver" || failed=1
    check_package_lock "$WEBSITE_LOCK" "$ver" || failed=1
    check_android_gradle "$ver" "$build" || failed=1
    check_ios_pbxproj "$ver" "$build" || failed=1
    check_rune_app "$ver" "$build" || failed=1

    if [[ "$failed" -ne 0 ]]; then
        echo "Version check failed. Run ./scripts/version.sh sync to fix." >&2
        exit 1
    fi
    echo "Version check passed: $ver (build $build)"
}

cmd_bump() {
    local kind="${1:-minor}"
    local ver build major minor patch new_ver new_build
    ver="$(read_version)"
    build="$(read_build)"

    IFS='.' read -r major minor patch <<< "$ver"
    case "$kind" in
        major)
            new_ver="$((major + 1)).0.0"
            ;;
        minor)
            new_ver="${major}.$((minor + 1)).0"
            ;;
        patch)
            new_ver="${major}.${minor}.$((patch + 1))"
            ;;
        current)
            new_ver="$ver"
            ;;
        *)
            echo "error: unknown bump kind '$kind' (expected minor, patch, major, or current)" >&2
            exit 2
            ;;
    esac
    new_build="$((build + 1))"

    printf '%s\n' "$new_ver" > "$VERSION_FILE"
    printf '%s\n' "$new_build" > "$BUILD_FILE"
    cmd_sync
}

main() {
    local cmd="${1:-}"
    case "$cmd" in
        -h|--help|"")
            usage
            [[ -n "$cmd" ]] && exit 0 || exit 2
            ;;
        sync)
            shift
            [[ $# -eq 0 ]] || { echo "error: sync takes no arguments" >&2; exit 2; }
            cmd_sync
            ;;
        check)
            shift
            [[ $# -eq 0 ]] || { echo "error: check takes no arguments" >&2; exit 2; }
            cmd_check
            ;;
        bump)
            shift
            [[ $# -le 1 ]] || { echo "error: bump takes at most one argument" >&2; exit 2; }
            cmd_bump "${1:-minor}"
            ;;
        *)
            echo "error: unknown command '$cmd'" >&2
            usage >&2
            exit 2
            ;;
    esac
}

main "$@"
