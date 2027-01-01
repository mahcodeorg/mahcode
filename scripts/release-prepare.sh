#!/usr/bin/env bash
# First step of the Release button (.github/workflows/release.yml): check that
# main may be released, make the version commit, and put it into a git bundle.
# Nothing is pushed: the other jobs build and test the bundled commit, and
# release-publish.sh pushes it after they pass.
#
# Usage: release-prepare.sh <minor|patch|major|current> <bundle file>
# "current" releases the version that VERSION already names (test builds carry the
# number of the release they lead to). The others raise a VERSION that is released.
# Needs GH_TOKEN and GITHUB_REPOSITORY. Run on a checkout of the commit to
# release.
set -euo pipefail

[[ $# -eq 2 ]] || { echo "usage: $0 <minor|patch|major|current> <bundle file>" >&2; exit 2; }
bump="$1"
bundle="$2"
case "$bump" in minor | patch | major | current) ;; *) echo "error: unknown bump '$bump'" >&2; exit 2 ;; esac

fail() {
    echo "::error title=Cannot release::$1" >&2
    exit 1
}

root="$(git rev-parse --show-toplevel)"
cd "$root"
mkdir -p "$(dirname "$bundle")"
bundle="$(cd "$(dirname "$bundle")" && pwd)/$(basename "$bundle")"

[[ "${GITHUB_REF:-}" == "refs/heads/main" ]] ||
    fail "releases are made from main only (this run is on '${GITHUB_REF:-unknown}')."

base="$(git rev-parse HEAD)"
ci="$(gh api "repos/${GITHUB_REPOSITORY}/actions/workflows/ci.yml/runs?head_sha=${base}&branch=main&per_page=1" \
    --jq '.workflow_runs[0] // empty | "\(.status) \(.conclusion)"')"
[[ "$ci" == "completed success" ]] ||
    fail "the ci workflow is not green for ${base:0:8} (${ci:-no run}). Wait for it, or fix main, then start again."

./scripts/version.sh check
current="v$(tr -d '[:space:]' <VERSION)"
if [[ "$bump" != current && -z "$(git ls-remote --tags origin "refs/tags/$current")" ]]; then
    fail "$current is not released yet, so '$bump' would skip it. Choose 'current'."
fi
./scripts/version.sh bump "$bump"
version="$(tr -d '[:space:]' <VERSION)"
build="$(tr -d '[:space:]' <BUILD_NUMBER)"
tag="v$version"

if [[ -n "$(git ls-remote --tags origin "refs/tags/$tag")" ]]; then
    fail "tag $tag already exists. See docs/guides/releasing.md."
fi

git config user.name "github-actions[bot]"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
git add -u
git commit -q -m "chore(release): $tag (build $build)"
[[ -z "$(git status --porcelain --untracked-files=no)" ]] ||
    fail "files changed after the version commit."
./scripts/version.sh check

git bundle create "$bundle" HEAD "^$base"
echo "Prepared $tag (build $build) as $(git rev-parse HEAD) on top of $base"
