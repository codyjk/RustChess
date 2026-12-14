#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Write Texel training positions from the events of fastchess matches.

Each output line is `FEN;result;next_move`: a position after an engine move, the game result from
White's point of view (1, 0.5, or 0), and the move that the engine played next (or `-`). Games
that did not end normally (time losses, crashes) are left out, and so are the first plies after
the opening book. `chess dev texel` reads the file, and keeps only the quiet positions.

With --valid FILE, the positions of every tenth game go to FILE, not to the output. Use FILE as
the --validation file of `chess dev texel`: its games are not in the training data.
"""

import argparse
import json
import sys
from collections.abc import Iterator
from pathlib import Path
from typing import Any, TextIO

from harness import log, setup_logging

RESULTS = {"1-0": "1", "0-1": "0", "1/2-1/2": "0.5"}
# Leave out positions this close to the opening book: they come from the book, not the engines.
SKIP_PLIES = 4
# With --valid, each game with a number divisible by this goes to the validation file.
VALIDATION_EVERY = 10


def positions(run: Path) -> Iterator[tuple[int, str]]:
    """Yield the game number and the output line of each position in the run."""
    games: dict[int, list[dict[str, Any]]] = {}
    finished: dict[int, str] = {}
    with (run / "events.ndjson").open() as events:
        for line in events:
            if '"event":"move"' in line:
                event = json.loads(line)
                if event.get("legal") and "fen" in event:
                    games.setdefault(event["game"], []).append(event)
            elif '"event":"game_finished"' in line:
                event = json.loads(line)
                if event.get("termination") == "normal" and event.get("result") in RESULTS:
                    finished[event["game"]] = RESULTS[event["result"]]
    for game, result in finished.items():
        moves = sorted(games.get(game, []), key=lambda event: event["ply"])
        for i, event in enumerate(moves[SKIP_PLIES:], start=SKIP_PLIES):
            next_move = moves[i + 1]["move"] if i + 1 < len(moves) else "-"
            yield game, f"{event['fen']};{result};{next_move}"


def write_positions(runs: list[Path], output: TextIO, valid: TextIO | None) -> None:
    """Write the positions of the runs to the output, or to the validation file."""
    counts = {"training": 0, "validation": 0}
    for run in runs:
        for game, line in positions(run):
            if valid is not None and game % VALIDATION_EVERY == 0:
                print(line, file=valid)
                counts["validation"] += 1
            else:
                print(line, file=output)
                counts["training"] += 1
    log.info("%d positions, %d validation positions", counts["training"], counts["validation"])


def main() -> None:
    """Parse the command line and write the positions."""
    setup_logging()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", type=Path, nargs="+", help="run folders in tune/runs/")
    parser.add_argument("--valid", type=Path, help="the file for the validation positions")
    args = parser.parse_args()
    if args.valid is None:
        write_positions(args.runs, sys.stdout, None)
    else:
        with args.valid.open("w") as valid:
            write_positions(args.runs, sys.stdout, valid)


if __name__ == "__main__":
    main()
