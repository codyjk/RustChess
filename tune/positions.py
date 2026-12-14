#!/usr/bin/env python3
"""Write Texel training positions from the events of fastchess matches.

Usage: tune/positions.py RUN_DIR... > tune/data/positions.txt

Each output line is `FEN;result;next_move`: a position after an engine move, the game result from
White's point of view (1, 0.5, or 0), and the move that the engine played next (or `-`). Games
that did not end normally (time losses, crashes) are left out, and so are the first plies after
the opening book. `chess dev texel` reads the file, and keeps only the quiet positions.
"""

import json
import sys
from pathlib import Path

RESULTS = {"1-0": "1", "0-1": "0", "1/2-1/2": "0.5"}
# Leave out positions this close to the opening book: they come from the book, not the engines.
SKIP_PLIES = 4


def positions(run: Path):
    games = {}
    finished = {}
    with (run / "events.ndjson").open() as f:
        for line in f:
            if '"event":"move"' in line:
                event = json.loads(line)
                if event.get("legal") and "fen" in event:
                    games.setdefault(event["game"], []).append(event)
            elif '"event":"game_finished"' in line:
                event = json.loads(line)
                if event.get("termination") == "normal" and event.get("result") in RESULTS:
                    finished[event["game"]] = RESULTS[event["result"]]
    for game, result in finished.items():
        moves = sorted(games.get(game, []), key=lambda e: e["ply"])
        for i, event in enumerate(moves):
            if i < SKIP_PLIES:
                continue
            next_move = moves[i + 1]["move"] if i + 1 < len(moves) else "-"
            yield f"{event['fen']};{result};{next_move}"


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    count = 0
    for run in sys.argv[1:]:
        for line in positions(Path(run)):
            print(line)
            count += 1
    print(f"{count} positions", file=sys.stderr)


if __name__ == "__main__":
    main()
