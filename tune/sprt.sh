#!/usr/bin/env bash
# Plays a match between two git revisions of the engine with fastchess, and records the result.
#
# Usage: tune/sprt.sh BASE CAND
#
# BASE and CAND are git revisions: a commit, a branch, or a tag. The script builds each revision
# one time to tune/bin/<commit>. CAND plays BASE from random openings of the 8moves_v3 book.
# Each opening is played twice, with the colors reversed. The engines use 1 thread and no
# opening book. By default the match is an SPRT: it stops when the test accepts H1 (CAND is
# better by ELO1 or more) or H0 (CAND is not better by ELO0 or more). The match writes the
# games, the fastchess events, and the output to tune/runs/<id>/, and adds one line to
# tune/ledger.tsv. Run tune/setup.sh first.
#
# Settings (environment variables):
#   TC           time control, in fastchess format (default 8+0.08)
#   CONCURRENCY  games at the same time (default: the number of CPUs minus 2)
#   ELO0, ELO1   SPRT bounds, in logistic Elo (default 0 and 10)
#   ALPHA, BETA  SPRT error rates (default 0.05 and 0.05)
#   MAX_ROUNDS   game pairs before the SPRT stops with no result (default 10000)
#   GAMES        if set, play this number of games with no SPRT
#   HASH         Hash option, in MB (default 16)
#   NOTE         text for the ledger
set -euo pipefail

if [[ $# -ne 2 ]]; then
    sed -n '2,23s/^# \{0,1\}//p' "$0" >&2
    exit 2
fi

TUNE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(dirname "$TUNE")
FASTCHESS=$TUNE/tools/bin/fastchess
BOOK=$TUNE/books/8moves_v3.pgn
LEDGER=$TUNE/ledger.tsv

CPUS=$(getconf _NPROCESSORS_ONLN)
TC=${TC:-8+0.08}
CONCURRENCY=${CONCURRENCY:-$((CPUS > 3 ? CPUS - 2 : 1))}
ELO0=${ELO0:-0}
ELO1=${ELO1:-10}
ALPHA=${ALPHA:-0.05}
BETA=${BETA:-0.05}
MAX_ROUNDS=${MAX_ROUNDS:-10000}
GAMES=${GAMES:-}
HASH=${HASH:-16}
NOTE=${NOTE:-}

for file in "$FASTCHESS" "$BOOK"; do
    if [[ ! -e $file ]]; then
        echo "error: $file is missing. Run tune/setup.sh." >&2
        exit 1
    fi
done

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
        # All builds share one target folder, so the dependencies compile only one time.
        (cd "$worktree" && RUSTFLAGS="-C target-cpu=native" CARGO_TARGET_DIR="$TUNE/target" \
            cargo build --release --locked --quiet)
        mkdir -p "$TUNE/bin"
        cp "$TUNE/target/release/chess" "$binary.tmp"
        mv "$binary.tmp" "$binary"
        git -C "$ROOT" worktree remove --force "$worktree"
    fi
    echo "$commit"
}

base=$(build_revision "$1")
cand=$(build_revision "$2")

id=$(date +%Y%m%d-%H%M%S)-${base:0:7}-${cand:0:7}
run=$TUNE/runs/$id
mkdir -p "$run"

args=(
    -engine cmd="$TUNE/bin/$cand" args=uci name="cand-${cand:0:7}"
    -engine cmd="$TUNE/bin/$base" args=uci name="base-${base:0:7}"
    -each proto=uci tc="$TC" option.Threads=1 option.Hash="$HASH" option.OwnBook=false
    -openings file="$BOOK" format=pgn order=random
    -repeat -concurrency "$CONCURRENCY" -recover -ratinginterval 20
    -pgnout file="$run/games.pgn" -events file="$run/events.ndjson"
)
if [[ -n $GAMES ]]; then
    args+=(-rounds $(((GAMES + 1) / 2)))
    sprt=none
else
    args+=(-rounds "$MAX_ROUNDS" -sprt elo0="$ELO0" elo1="$ELO1" alpha="$ALPHA" beta="$BETA"
        model=logistic)
    sprt="[$ELO0,$ELO1]"
fi

echo "Run $id: cand $2 ($cand) vs base $1 ($base), tc $TC, sprt $sprt" >&2
# fastchess writes config.json to the current folder, so it runs in the run folder. Engines
# made before the Threads option use the global Rayon pool: RAYON_NUM_THREADS=1 keeps them at
# 1 thread too.
status=0
(cd "$run" && RAYON_NUM_THREADS=1 "$FASTCHESS" "${args[@]}") 2>&1 | tee "$run/output.txt" ||
    status=$?

# Read the last summary of the output. The numbers are for CAND, the first engine.
out=$run/output.txt
games_line=$(grep -E '^Games: ' "$out" | tail -n 1 || true)
elo_line=$(grep -E '^Elo: ' "$out" | tail -n 1 || true)
field() { sed -nE "s/.*$1: ([-0-9.]+).*/\\1/p" <<<"$games_line"; }
games=$(field Games)
wins=$(field Wins)
losses=$(field Losses)
draws=$(field Draws)
elo=$(sed -nE 's/^Elo: ([-0-9.inf]+) \+\/- ([0-9.inf]+).*/\1/p' <<<"$elo_line")
elo_error=$(sed -nE 's/^Elo: ([-0-9.inf]+) \+\/- ([0-9.inf]+).*/\2/p' <<<"$elo_line")
llr=$(grep -E '^LLR: ' "$out" | tail -n 1 | sed -nE 's/^LLR: ([-0-9.]+).*/\1/p' || true)
if grep -q 'H1 was accepted' "$out"; then
    result=H1
elif grep -q 'H0 was accepted' "$out"; then
    result=H0
elif [[ $status -ne 0 ]]; then
    result=error
else
    result=done
fi
# Games that did not end on the board (time losses, illegal moves, crashes), by the engine that
# lost them. In the PGN, the Result tag comes before the Termination tag.
read -r abnormal base_abnormal < <(awk -v cand="cand-${cand:0:7}" '
    /^\[White / { split($0, a, "\""); white = a[2] }
    /^\[Black / { split($0, a, "\""); black = a[2] }
    /^\[Result / { split($0, a, "\""); result = a[2] }
    /^\[Termination / {
        split($0, a, "\"")
        if (a[2] != "normal") {
            loser = result == "1-0" ? black : (result == "0-1" ? white : "")
            if (loser == cand) c++; else o++
        }
    }
    END { print c + 0, o + 0 }' "$run/games.pgn" 2>/dev/null || echo 0 0)

if [[ ! -f $LEDGER ]]; then
    printf 'date\tbase\tcand\ttc\tsprt\tgames\twins\tlosses\tdraws\telo\telo_error\tllr\tresult\tabnormal\tbase_abnormal\trun\tnote\n' \
        >"$LEDGER"
fi
printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
    "$(date +%Y-%m-%dT%H:%M)" "$base" "$cand" "$TC" "$sprt" "${games:-0}" "${wins:-0}" \
    "${losses:-0}" "${draws:-0}" "${elo:-}" "${elo_error:-}" "${llr:-}" "$result" \
    "${abnormal:-0}" "${base_abnormal:-0}" "$id" "$NOTE" >>"$LEDGER"

echo "Result: $result, Elo ${elo:-?} +/- ${elo_error:-?}, $games games. Abnormal endings:" \
    "$abnormal lost by CAND, $base_abnormal lost by BASE. Ledger: tune/ledger.tsv" >&2
