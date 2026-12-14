#!/usr/bin/env bash
# Plays fast games of one revision against itself, to make Texel training data.
#
# Usage: tune/selfplay.sh REV GAMES
#
# The engines search to a fixed depth, so the games are fast and the CPU load does not change
# them. Openings come from the 8moves_v3 book, one game for each opening: the engine is
# deterministic, so a second game with the colors reversed would repeat the first. The games and
# events go to tune/runs/<id>/, and tune/positions.py reads them:
#
#   tune/positions.py tune/runs/<id> > tune/data/positions.txt
#
# Settings, from the environment:
#   DEPTH        search depth (default 8)
#   CONCURRENCY  games at the same time (default: number of CPUs minus 2)
set -euo pipefail

if [[ $# -ne 2 ]]; then
    sed -n '2,15s/^# \{0,1\}//p' "$0" >&2
    exit 2
fi

TUNE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(dirname "$TUNE")
FASTCHESS=$TUNE/tools/bin/fastchess
BOOK=$TUNE/books/8moves_v3.pgn
# shellcheck source=tune/lib.sh
source "$TUNE/lib.sh"

CPUS=$(getconf _NPROCESSORS_ONLN)
DEPTH=${DEPTH:-8}
CONCURRENCY=${CONCURRENCY:-$((CPUS > 3 ? CPUS - 2 : 1))}

rev=$(build_revision "$1")
games=$2
id="$(date +%Y%m%d-%H%M%S)-selfplay-${rev:0:7}"
run=$TUNE/runs/$id
mkdir -p "$run"
echo "Run $id: $games games of ${rev:0:7} against itself at depth $DEPTH" >&2

(cd "$run" && RAYON_NUM_THREADS=1 $KEEP_AWAKE "$FASTCHESS" \
    -engine cmd="$TUNE/bin/$rev" args=uci name="a-${rev:0:7}" \
    -engine cmd="$TUNE/bin/$rev" args=uci name="b-${rev:0:7}" \
    -each proto=uci tc=inf depth="$DEPTH" option.Threads=1 option.OwnBook=false option.Hash=16 \
    -openings file="$BOOK" format=pgn order=random \
    -rounds "$games" -games 1 -concurrency "$CONCURRENCY" -recover \
    -pgnout file="$run/games.pgn" -events file="$run/events.ndjson") 2>&1 |
    grep -vE "^(Started|Finished) game" | tee "$run/output.txt" | tail -5
echo "Run folder: tune/runs/$id" >&2
