#!/usr/bin/env bash
set -euo pipefail

# Cut a release of mahcode: bump VERSION & BUILD_NUMBER, run all gates,
# commit, tag vX.Y.Z, and push main + tag to origin.
#
# Usage:
#   ./scripts/release.sh [minor|patch|major|current] [--dry-run]
#   ./scripts/release.sh --help

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION_FILE="$PROJECT_ROOT/VERSION"
BUILD_FILE="$PROJECT_ROOT/BUILD_NUMBER"

usage() {
    cat <<'EOF'
Usage: scripts/release.sh [minor|patch|major|current] [--dry-run]

Arguments:
  minor|patch|major   Version component to bump (default: minor)
  current             Release the version VERSION already names (not released yet)
  --dry-run           Print planned actions without modifying files or git state
  -h, --help          Show this help message
EOF
}

BUMP_KIND=""
DRY_RUN=0
for arg in "$@"; do
    case "$arg" in
        minor|patch|major|current)
            if [[ -n "$BUMP_KIND" ]]; then
                echo "error: bump kind specified multiple times" >&2
                exit 2
            fi
            BUMP_KIND="$arg"
            ;;
        --dry-run)
            DRY_RUN=1
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown argument '$arg'" >&2
            usage >&2
            exit 2
            ;;
    esac
done
BUMP_KIND="${BUMP_KIND:-minor}"

cd "$PROJECT_ROOT"

CUR_VER="$(tr -d '[:space:]' < "$VERSION_FILE")"
CUR_BUILD="$(tr -d '[:space:]' < "$BUILD_FILE")"
IFS='.' read -r maj min pat <<< "$CUR_VER"
case "$BUMP_KIND" in
    major) NEW_VER="$((maj + 1)).0.0" ;;
    minor) NEW_VER="${maj}.$((min + 1)).0" ;;
    patch) NEW_VER="${maj}.${min}.$((pat + 1))" ;;
    current) NEW_VER="$CUR_VER" ;;
esac
NEW_BUILD="$((CUR_BUILD + 1))"
TAG="v${NEW_VER}"

preflight() {
    local branch dirty local_sha remote_sha
    branch="$(git rev-parse --abbrev-ref HEAD)"
    if [[ "$branch" != "main" ]]; then
        if [[ "$DRY_RUN" -eq 1 ]]; then
            echo "[dry-run] preflight warning: on branch '$branch' (release requires 'main')"
        else
            echo "error: must be on 'main' branch (currently on '$branch')" >&2
            exit 1
        fi
    fi

    dirty="$(git status --porcelain)"
    if [[ -n "$dirty" ]]; then
        if [[ "$DRY_RUN" -eq 1 ]]; then
            echo "[dry-run] preflight warning: working tree is dirty (release requires a clean tree)"
        else
            echo "error: working tree is not clean; commit or stash changes first" >&2
            exit 1
        fi
    fi

    if [[ "$DRY_RUN" -eq 1 ]]; then
        echo "[dry-run] would run: git fetch origin main --tags --quiet"
        if git rev-parse --verify "origin/main" >/dev/null 2>&1; then
            local_sha="$(git rev-parse HEAD)"
            remote_sha="$(git rev-parse origin/main)"
            if [[ "$local_sha" != "$remote_sha" ]]; then
                echo "[dry-run] preflight warning: HEAD ($local_sha) != origin/main ($remote_sha)"
            fi
        fi
    else
        git fetch origin main --tags --quiet
        local_sha="$(git rev-parse HEAD)"
        remote_sha="$(git rev-parse origin/main)"
        if [[ "$local_sha" != "$remote_sha" ]]; then
            echo "error: local main ($local_sha) is not up to date with origin/main ($remote_sha)" >&2
            exit 1
        fi
    fi

    if [[ "$BUMP_KIND" != "current" ]] &&
        ! git rev-parse --verify "refs/tags/v${CUR_VER}" >/dev/null 2>&1; then
        echo "error: v${CUR_VER} is not released yet, so '$BUMP_KIND' would skip it; use 'current'" >&2
        exit 1
    fi

    if git rev-parse --verify "refs/tags/${TAG}" >/dev/null 2>&1; then
        echo "error: tag '$TAG' already exists" >&2
        exit 1
    fi
}

preflight

echo "Release plan: ${CUR_VER} (build ${CUR_BUILD}) -> ${NEW_VER} (build ${NEW_BUILD}) [${BUMP_KIND}]"

if [[ "$DRY_RUN" -eq 1 ]]; then
    cat <<EOF
[dry-run] would run: ./scripts/version.sh bump $BUMP_KIND
[dry-run] would run: cargo check --workspace
[dry-run] would run: cargo test --workspace
[dry-run] would run: cargo clippy --workspace -- -D warnings
[dry-run] would run: ./scripts/check-naming.sh
[dry-run] would stage version files: VERSION BUILD_NUMBER Cargo.toml Cargo.lock crates/*/Cargo.toml frontend/package.json frontend/package-lock.json website/package.json website/package-lock.json frontend/android/app/build.gradle frontend/ios/App/App.xcodeproj/project.pbxproj linux/Cargo.toml linux/Cargo.lock rune-app/Cargo.toml rune-app/Cargo.lock rune-app/AndroidManifest.xml
[dry-run] would run: git commit -m "chore(release): ${TAG} (build ${NEW_BUILD})"
[dry-run] would run: git tag -a "${TAG}" -m "Release ${TAG} (build ${NEW_BUILD})"
[dry-run] would run: git push origin main "${TAG}"
EOF
    exit 0
fi

echo "==> Bumping version ($BUMP_KIND)"
"$PROJECT_ROOT/scripts/version.sh" bump "$BUMP_KIND"

echo "==> Running gates"
cargo check --workspace
cargo test --workspace
cargo clippy --workspace -- -D warnings
"$PROJECT_ROOT/scripts/check-naming.sh"

echo "==> Committing and tagging $TAG"
git add \
    VERSION \
    BUILD_NUMBER \
    Cargo.toml \
    Cargo.lock \
    crates/*/Cargo.toml \
    frontend/package.json \
    frontend/package-lock.json \
    website/package.json \
    website/package-lock.json \
    frontend/android/app/build.gradle \
    frontend/ios/App/App.xcodeproj/project.pbxproj \
    linux/Cargo.toml \
    linux/Cargo.lock \
    rune-app/Cargo.toml \
    rune-app/Cargo.lock \
    rune-app/AndroidManifest.xml

git commit -m "chore(release): ${TAG} (build ${NEW_BUILD})"

# CI checks the committed files, so a version file left out must stop the tag.
if ! git diff --quiet; then
    echo "error: uncommitted changes remain after the release commit; not tagging:" >&2
    git diff --name-only >&2
    exit 1
fi
git tag -a "$TAG" -m "Release ${TAG} (build ${NEW_BUILD})"

echo "==> Pushing main and $TAG to origin"
git push origin main "$TAG"

echo "==> Released $TAG (build $NEW_BUILD)"
