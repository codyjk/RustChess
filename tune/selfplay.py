#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Play fast games of one revision against itself, to make Texel training data.

The engines search to a fixed depth, so the games are fast, and the CPU load does not change
them. Openings come from the 8moves_v3 book, one game for each opening: the engine is
deterministic, so a second game with the colors reversed would repeat the first. The games and
events go to tune/runs/<id>/, and tune/positions.py reads them:

    tune/positions.py --valid tune/data/valid.txt tune/runs/<id> > tune/data/train.txt
"""

import argparse

from harness import (
    BIN,
    BOOK,
    FASTCHESS,
    build_revision,
    default_concurrency,
    log,
    new_run,
    require,
    run_fastchess,
    setup_logging,
)


def parse_args() -> argparse.Namespace:
    """Parse the command line."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rev", help="the revision to play")
    parser.add_argument("games", type=int, help="the number of games")
    parser.add_argument("--depth", type=int, default=8, help="search depth (default 8)")
    parser.add_argument(
        "--concurrency",
        type=int,
        default=default_concurrency(),
        help="games at the same time (default: the number of CPUs minus 2)",
    )
    return parser.parse_args()


def main() -> None:
    """Build the revision and play the games."""
    setup_logging()
    args = parse_args()
    require(FASTCHESS, BOOK)
    rev = build_revision(args.rev)
    run = new_run(f"selfplay-{rev[:7]}")
    log.info(
        "Run %s: %d games of %s against itself at depth %d", run.name, args.games, rev, args.depth
    )

    engine = [f"cmd={BIN / rev}", "args=uci"]
    status, _ = run_fastchess(
        [
            *("-engine", *engine, f"name=a-{rev[:7]}", "-engine", *engine, f"name=b-{rev[:7]}"),
            *("-each", "proto=uci", "tc=inf", f"depth={args.depth}", "option.Threads=1"),
            *("option.OwnBook=false", "option.Hash=16"),
            *("-openings", f"file={BOOK}", "format=pgn", "order=random"),
            *("-rounds", str(args.games), "-games", "1"),
            *("-concurrency", str(args.concurrency), "-recover"),
            *("-pgnout", f"file={run / 'games.pgn'}", "-events", f"file={run / 'events.ndjson'}"),
        ],
        run,
    )
    log.info("Run folder: tune/runs/%s", run.name)
    raise SystemExit(status)


if __name__ == "__main__":
    main()
