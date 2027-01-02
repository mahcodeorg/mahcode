#!/usr/bin/env bash
# Last step of .github/workflows/release.yml: publish a release all at once.
#
#   1. make a draft release and upload every file,
#   2. compare the draft's assets with the local ones,
#   3. Release button only: push the version commit and the tag,
#   4. make the release public and latest.
#
# Safe to run again after a failure at any point.
#
# Usage: release-publish.sh <directory with the release files> [--push]
# Run on a checkout of the release commit. --push: the commit and tag are not on
# GitHub yet. Needs GH_TOKEN and GITHUB_REPOSITORY.
set -euo pipefail

[[ $# -ge 1 ]] || { echo "usage: $0 <directory> [--push]" >&2; exit 2; }
dir="$(cd "$1" && pwd)"
push=0
[[ "${2:-}" != "--push" ]] || push=1

fail() {
    echo "::error title=Release not published::$1" >&2
    exit 1
}

root="$(git rev-parse --show-toplevel)"
cd "$root"
commit="$(git rev-parse HEAD)"
version="$(tr -d '[:space:]' <VERSION)"
build="$(tr -d '[:space:]' <BUILD_NUMBER)"
tag="v$version"
repo="${GITHUB_REPOSITORY}"
export GH_REPO="$repo"
# Next to the release files, so that nothing lands in the checkout.
work="$(mktemp -d "$dir.work.XXXXXX")"
trap 'git worktree remove --force "$work/merge" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT

# The commit the tag on GitHub points to, or nothing.
remote_tag() {
    git ls-remote --tags origin "refs/tags/$tag" "refs/tags/$tag^{}" |
        awk '/\^\{\}$/ { peeled = $1; next } { plain = $1 } END { print peeled ? peeled : plain }'
}

# "<id> <draft>" of every release with this tag.
releases() {
    gh api "repos/$repo/releases?per_page=100" --paginate \
        --jq ".[] | select(.tag_name == \"$tag\") | \"\(.id) \(.draft)\""
}

tagged="$(remote_tag)"
if [[ -n "$tagged" && "$tagged" != "$commit" ]]; then
    fail "tag $tag already points to ${tagged:0:8}, not to ${commit:0:8}. See docs/guides/releasing.md."
fi
if [[ -z "$tagged" && "$push" -eq 0 ]]; then
    fail "tag $tag is not on GitHub."
fi

found="$(releases)"
if grep -q ' false$' <<<"$found"; then
    [[ "$tagged" == "$commit" ]] || fail "$tag is already public, but has no tag."
    echo "$tag is already published; nothing to do."
    exit 0
fi

# Drafts left by an earlier attempt are replaced. A disk image or APK that was
# added to one by hand is kept.
by_hand=("mahcode-$version-arm64.dmg" "mahcode-$version-android-arm64.apk")
if [[ -n "$found" ]]; then
    # (Not piped into grep -q: gh would be killed by the closed pipe, and with
    # pipefail that reads as "no such file".)
    names="$(gh release view "$tag" --json assets --jq '.assets[].name')"
    for file in "${by_hand[@]}"; do
        if [[ ! -f "$dir/$file" ]] && grep -qxF "$file" <<<"$names"; then
            gh release download "$tag" --pattern "$file" --dir "$dir"
        fi
    done
    while read -r id _; do
        echo "Removing the draft of an earlier attempt ($id)"
        gh api -X DELETE "repos/$repo/releases/$id"
    done <<<"$found"
fi

./scripts/release-assets.sh sums "$version" "$dir"

gh release create "$tag" --draft --title "$tag" --notes "Publishing…"
gh release upload "$tag" "$dir"/* --clobber

for file in "$dir"/*; do
    echo "${file##*/} $(wc -c <"$file" | tr -d ' ') uploaded"
done | LC_ALL=C sort >"$work/expected"
gh release view "$tag" --json assets --jq '.assets[] | "\(.name) \(.size) \(.state)"' |
    LC_ALL=C sort >"$work/actual"
if ! diff -u "$work/expected" "$work/actual"; then
    fail "the draft's assets differ from the built files (above: - expected, + on GitHub)."
fi
echo "The draft has all $(wc -l <"$work/expected" | tr -d ' ') files."

# The tested commit goes to main unchanged when main has not moved. When it has,
# main gets a merge of it; the tag stays on the tested commit either way.
push_release() {
    local attempt head new base
    git config user.name "github-actions[bot]"
    git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
    base="$(git rev-parse "$commit^")"
    git tag -f -a "$tag" -m "Release $tag (build $build)" "$commit" >/dev/null
    for attempt in 1 2 3 4 5; do
        git fetch -q origin main
        head="$(git rev-parse FETCH_HEAD)"
        if [[ "$head" == "$base" ]]; then
            new="$commit"
        else
            echo "main moved to ${head:0:8} during the release; merging the version commit"
            [[ "$(git show "$head:VERSION")" == "$(git show "$base:VERSION")" ]] ||
                fail "VERSION on main changed during this run. Start a new release."
            git worktree remove --force "$work/merge" >/dev/null 2>&1 || true
            git worktree add -q --detach "$work/merge" "$head"
            git -C "$work/merge" merge -q --no-ff -m "chore(release): merge $tag into main" "$commit" ||
                fail "the version commit does not merge into main. Start a new release."
            "$work/merge/scripts/version.sh" sync
            if ! git -C "$work/merge" diff --quiet; then
                git -C "$work/merge" commit -q -a --amend --no-edit
            fi
            "$work/merge/scripts/version.sh" check
            new="$(git -C "$work/merge" rev-parse HEAD)"
        fi
        if git push --atomic origin "$new:refs/heads/main" "refs/tags/$tag"; then
            echo "Pushed main (${new:0:8}) and $tag (${commit:0:8})"
            return 0
        fi
        echo "Push rejected (attempt $attempt)"
    done
    fail "could not push main and $tag (see git's message above)."
}

if [[ -z "$tagged" ]]; then
    push_release
fi

gh api "repos/$repo/releases/generate-notes" -f "tag_name=$tag" --jq .body >"$work/notes.md"

# A patch of an older line must not take "latest" from a newer release.
latest="$(gh api "repos/$repo/releases/latest" --jq .tag_name 2>/dev/null || true)"
make_latest=true
if [[ "$latest" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ &&
    "$(printf '%s\n%s\n' "$latest" "$tag" | sort -V | tail -n 1)" != "$tag" ]]; then
    make_latest=false
    echo "::warning::$latest is newer than $tag, so it stays the latest release."
fi

gh release edit "$tag" --notes-file "$work/notes.md" \
    --draft=false --prerelease=false --latest="$make_latest"
echo "Published $tag"
