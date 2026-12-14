#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Estimate the rating of a git revision with games against Stockfish at fixed strength levels.

For each level, REV plays games against Stockfish with UCI_LimitStrength and UCI_Elo set to that
level, from random openings of the 8moves_v3 book, with the colors reversed for each opening.
Each level gives an estimate: the level plus the Elo difference that fastchess measures. The
script combines the estimates, each weighted by 1 / error^2, and adds one line for each level and
one summary line to tune/gauntlet.tsv.

Stockfish calibrates UCI_Elo at longer time controls than the default here, so the estimate is an
anchor for trends between revisions, not an exact rating. Compare only results with the same
settings. Run tune/install_tools.py first (it builds Stockfish).
"""

import argparse
import math
import time

from harness import (
    BIN,
    BOOK,
    FASTCHESS,
    STOCKFISH,
    TUNE,
    abnormal_endings,
    build_revision,
    check_stockfish,
    default_concurrency,
    last_elo,
    last_score,
    log,
    new_run,
    require,
    run_fastchess,
    setup_logging,
)

LEDGER = TUNE / "gauntlet.tsv"
LEDGER_COLUMNS = [
    "date",
    "rev",
    "commit",
    "tc",
    "level",
    "games",
    "wins",
    "losses",
    "draws",
    "abnormal",
    "stockfish_abnormal",
    "elo",
    "error",
    "estimate",
]
# The lowest UCI_Elo of Stockfish 17.1.
MIN_LEVEL = 1320
# Stop if Stockfish loses more than this fraction of the games by a time loss, an illegal move, or
# a crash. Such losses show a problem in the setup, not in the engine.
MAX_STOCKFISH_ABNORMAL = 0.02


def parse_args() -> argparse.Namespace:
    """Parse the command line."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rev", help="the revision to rate")
    parser.add_argument(
        "--levels",
        type=int,
        nargs="+",
        default=[2200, 2500, 2800, 3100],
        help=f"Stockfish UCI_Elo levels (default %(default)s; the minimum is {MIN_LEVEL})",
    )
    parser.add_argument("--games", type=int, default=200, help="games for each level (200)")
    parser.add_argument("--tc", default="8+0.08", help="time control (default %(default)s)")
    parser.add_argument(
        "--concurrency",
        type=int,
        default=default_concurrency(),
        help="games at the same time (default: the number of CPUs minus 2)",
    )
    args = parser.parse_args()
    if min(args.levels) < MIN_LEVEL:
        parser.error(f"the lowest level is {MIN_LEVEL}")
    return args


def write_row(row: dict[str, object]) -> None:
    """Add a row to the ledger, and make the ledger if it does not exist."""
    if not LEDGER.exists():
        LEDGER.write_text("\t".join(LEDGER_COLUMNS) + "\n")
    with LEDGER.open("a") as ledger:
        ledger.write("\t".join(str(row.get(column, "-")) for column in LEDGER_COLUMNS) + "\n")


def main() -> None:
    """Play each level, and write the estimates to the ledger."""
    setup_logging()
    args = parse_args()
    require(FASTCHESS, STOCKFISH, BOOK)
    check_stockfish()
    rev = build_revision(args.rev)
    run = new_run(f"gauntlet-{rev[:7]}")
    log.info(
        "Run %s: %s (%s) against Stockfish at %s, %d games each, tc %s",
        run.name,
        args.rev,
        rev,
        args.levels,
        args.games,
        args.tc,
    )

    common_columns = {
        "date": time.strftime("%Y-%m-%d"),
        "rev": args.rev,
        "commit": rev,
        "tc": args.tc,
    }
    estimates: list[tuple[float, float]] = []
    for level in args.levels:
        level_run = run / f"level-{level}"
        level_run.mkdir()
        _, output = run_fastchess(
            [
                *("-engine", f"cmd={BIN / rev}", "args=uci", f"name=rustchess-{rev[:7]}"),
                *("option.Threads=1", "option.Hash=16", "option.OwnBook=false"),
                *("-engine", f"cmd={STOCKFISH}", f"name=stockfish-{level}", "option.Threads=1"),
                *("option.Hash=16", "option.UCI_LimitStrength=true", f"option.UCI_Elo={level}"),
                *("-each", "proto=uci", f"tc={args.tc}"),
                *("-openings", f"file={BOOK}", "format=pgn", "order=random"),
                *("-rounds", str((args.games + 1) // 2), "-games", "2", "-repeat"),
                *("-concurrency", str(args.concurrency), "-recover"),
                *("-pgnout", f"file={level_run / 'games.pgn'}"),
            ],
            level_run,
            quiet=True,
        )
        # The numbers are for the first engine: the revision.
        score = last_score(output)
        elo = last_elo(output)
        if score is None or elo is None:
            raise SystemExit(f"error: no result from fastchess; see {level_run / 'output.txt'}")
        abnormal = abnormal_endings(level_run / "games.pgn")
        stockfish_abnormal = abnormal.pop(f"stockfish-{level}", 0)
        if stockfish_abnormal > MAX_STOCKFISH_ABNORMAL * score.games:
            raise SystemExit(
                f"Stockfish lost {stockfish_abnormal} of {score.games} games by a time loss, an"
                f" illegal move, or a crash; see {level_run / 'output.txt'}"
            )
        # A score of 0% or 100% gives an infinite Elo difference: that level gives no estimate.
        estimate: float | None = None
        if elo.is_finite:
            estimate = level + float(elo.value)
            estimates.append((estimate, float(elo.error)))
        write_row(
            common_columns
            | {
                "level": level,
                "games": score.games,
                "wins": score.wins,
                "losses": score.losses,
                "draws": score.draws,
                "abnormal": sum(abnormal.values()),
                "stockfish_abnormal": stockfish_abnormal,
                "elo": elo.value,
                "error": elo.error,
                "estimate": "-" if estimate is None else f"{estimate:.0f}",
            }
        )
        log.info(
            "Stockfish %d: %d wins, %d losses, %d draws; Elo %s +/- %s; estimate %s",
            level,
            score.wins,
            score.losses,
            score.draws,
            elo.value,
            elo.error,
            "-" if estimate is None else f"{estimate:.0f}",
        )

    if not estimates:
        raise SystemExit(
            "No level gave an estimate. Choose levels closer to the engine's strength."
        )
    weights = [1 / error**2 for _, error in estimates]
    rating = sum(w * e for w, (e, _) in zip(weights, estimates, strict=True)) / sum(weights)
    error = math.sqrt(1 / sum(weights))
    write_row(
        common_columns | {"level": "all", "error": f"{error:.0f}", "estimate": f"{rating:.0f}"}
    )
    log.info("Estimated rating: %.0f +/- %.0f. Ledger: tune/gauntlet.tsv", rating, error)


if __name__ == "__main__":
    main()
