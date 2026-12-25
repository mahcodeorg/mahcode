#!/usr/bin/env bash
# Keep build leftovers from filling the disk; reload-all.sh runs this after a
# successful daemon deploy.
#   - removes this checkout's target/debug
#   - empties target/release only once it has grown past RELEASE_LIMIT_GB
#   - prunes Docker build cache unused for 7 days (never images, containers, volumes)
# Best effort: it skips whatever it cannot do safely and always exits 0.
# Works with bash 3.2 and BSD tools (locks and timeouts go through perl).
set -u

RELEASE_LIMIT_GB="${RELEASE_LIMIT_GB:-15}"
DOCKER_TIMEOUT="${DOCKER_TIMEOUT:-300}" # seconds for the prune itself

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)" || exit 0
TARGET="$ROOT/target"
freed_kb=0
notes=""

note() { notes="${notes:+$notes; }$1"; }
size_kb() { du -sk "$1" 2>/dev/null | awk '{ print $1; exit }'; }
gb() { awk -v kb="$1" 'BEGIN { printf "%.1f GB", kb / 1048576 }'; }
real_dir() { (cd "$1" 2>/dev/null && pwd -P); }

# True when cargo builds into this checkout's own, non-symlinked target/.
own_target() {
    if [[ -L "$TARGET" ]]; then
        note "target/ skipped: it is a symlink"
        return 1
    fi
    [[ -d "$TARGET" ]] || return 1
    local dir
    for dir in "${CARGO_TARGET_DIR:-}" "${CARGO_BUILD_TARGET_DIR:-}"; do
        if [[ -n "$dir" && "$(cd "$ROOT" && real_dir "$dir")" != "$TARGET" ]]; then
            note "target/ skipped: CARGO_TARGET_DIR points elsewhere"
            return 1
        fi
    done
    # build.target-dir in a cargo config file moves it too.
    dir="$(cd "$ROOT" && cargo metadata --no-deps --offline --format-version 1 2>/dev/null |
        sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
    if [[ -z "$dir" || "$(real_dir "$dir")" != "$TARGET" ]]; then
        note "target/ skipped: cargo does not report it as the target directory"
        return 1
    fi
}

# True when a process runs from target/<profile>, e.g. the test binaries of a
# `cargo test`, which holds no cargo lock while they run.
in_use() {
    local procs
    procs="$(ps -A -ww -o args= 2>/dev/null)" || return 0
    case "$procs" in
        *"$TARGET/$1/"*) return 0 ;;
    esac
    # `cargo run` starts its binary by a relative path.
    printf '%s\n' "$procs" | grep -qE "^(\./)?target/$1/"
}

# Empty a profile folder while holding cargo's own locks. The lock files stay,
# so a cargo that starts meanwhile waits on them. Exit 3: cargo holds one.
empty_locked() {
    perl -e '
        use Fcntl qw(:flock);
        my $dir = shift;
        my %lock = map { $_ => 1 } qw(.cargo-lock .cargo-build-lock .cargo-artifact-lock);
        my @held;
        for my $name (sort keys %lock) {
            open(my $fh, ">>", "$dir/$name") or exit 1;
            flock($fh, LOCK_EX | LOCK_NB) or exit 3;
            push @held, $fh;
        }
        opendir(my $dh, $dir) or exit 1;
        my @gone = map { "$dir/$_" } grep { !/^\.\.?$/ && !$lock{$_} } readdir $dh;
        exit 0 unless @gone;
        exit(system("rm", "-rf", "--", @gone) ? 1 : 0);
    ' "$1"
}

# clean_profile <debug|release> <limit in KB; 0 = always>
clean_profile() {
    local name="$1" limit="$2" dir="$TARGET/$1" before after status
    [[ -d "$dir" ]] || return 0
    if [[ -L "$dir" ]]; then
        note "target/$name skipped: it is a symlink"
        return 0
    fi
    before="$(size_kb "$dir")"
    before="${before:-0}"
    if ((limit > 0 && before <= limit)); then
        note "target/$name kept at $(gb "$before")"
        return 0
    fi
    if in_use "$name"; then
        note "target/$name skipped: a process is running from it"
        return 0
    fi
    empty_locked "$dir"
    status=$?
    if ((status == 3)); then
        note "target/$name skipped: cargo is using it"
        return 0
    fi
    after="$(size_kb "$dir")"
    after="${after:-0}"
    ((before > after)) && freed_kb=$((freed_kb + before - after))
    if ((status == 0)); then
        note "target/$name cleared"
    else
        note "target/$name only partly cleared"
    fi
}

# with_timeout <seconds> <command...>; kills the whole process group on expiry.
with_timeout() {
    perl -e '
        my $secs = shift;
        my $pid = fork;
        exit 1 unless defined $pid;
        if (!$pid) { setpgrp(0, 0); exec @ARGV; exit 127 }
        setpgrp($pid, $pid);
        $SIG{ALRM} = sub { kill "KILL", -$pid; exit 124 };
        $SIG{INT} = $SIG{TERM} = sub { kill "KILL", -$pid; exit 130 };
        alarm $secs;
        waitpid $pid, 0;
        exit($? ? 1 : 0);
    ' "$@"
}

prune_docker() {
    command -v docker >/dev/null 2>&1 || return 0
    if ! with_timeout 10 docker info >/dev/null 2>&1; then
        note "Docker cache skipped: daemon not answering"
        return 0
    fi
    local out status total
    out="$(with_timeout "$DOCKER_TIMEOUT" docker builder prune -f --filter until=168h 2>/dev/null)"
    status=$?
    if ((status == 124)); then
        note "Docker cache prune timed out after ${DOCKER_TIMEOUT}s"
    elif ((status != 0)); then
        note "Docker cache prune failed"
    else
        # "Total: 1.2GB" (buildx) or "Total reclaimed space: 1.2GB" (classic).
        total="$(printf '%s\n' "$out" | sed -n 's/^Total[^:]*:[[:space:]]*//p' | tail -1)"
        note "Docker build cache freed ${total:-unknown}"
    fi
}

[[ "$RELEASE_LIMIT_GB" =~ ^[0-9]+$ ]] || RELEASE_LIMIT_GB=15
if ! command -v perl >/dev/null 2>&1; then
    echo "    cleanup skipped: perl not found"
    exit 0
fi
if own_target; then
    clean_profile debug 0
    clean_profile release $((10#$RELEASE_LIMIT_GB * 1048576))
fi
prune_docker
echo "    cleanup: freed $(gb "$freed_kb") from target/${notes:+ ($notes)}"
exit 0
