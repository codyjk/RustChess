# Shared code for the scripts in tune/. Source it after TUNE and ROOT are set.

# Keeps macOS awake during a match. When the system sleeps, all running games lose on time.
KEEP_AWAKE=""
if command -v caffeinate >/dev/null; then
    KEEP_AWAKE="caffeinate -ims"
fi

# Builds the revision $1 to tune/bin/<commit>, if that file does not exist. Prints the commit.
build_revision() {
    local commit binary worktree
    commit=$(git -C "$ROOT" rev-parse --verify --short=12 "$1^{commit}")
    binary=$TUNE/bin/$commit
    if [[ ! -x $binary ]]; then
        echo "Building $1 ($commit)..." >&2
        worktree=$TUNE/worktrees/$commit
        git -C "$ROOT" worktree remove --force "$worktree" 2>/dev/null || true
        git -C "$ROOT" worktree add --quiet --detach "$worktree" "$commit"
        # All builds share one target folder, so the dependencies compile only one time. Remove
        # the binary of the last build first, so that a failed build cannot leave it in place.
        # set -e does not stop this function, because it runs in a command substitution. Thus
        # check the build explicitly.
        rm -f "$TUNE/target/release/chess"
        if ! (cd "$worktree" && RUSTFLAGS="-C target-cpu=native" CARGO_TARGET_DIR="$TUNE/target" \
            cargo build --release --locked --quiet); then
            git -C "$ROOT" worktree remove --force "$worktree"
            echo "Error: the build of $1 ($commit) failed." >&2
            exit 1
        fi
        mkdir -p "$TUNE/bin"
        cp "$TUNE/target/release/chess" "$binary.tmp"
        mv "$binary.tmp" "$binary"
        git -C "$ROOT" worktree remove --force "$worktree"
    fi
    echo "$commit"
}

