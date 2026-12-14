#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Play a match between two git revisions of the engine with fastchess, and record the result.

BASE and CAND are git revisions: a commit, a branch, or a tag. The script builds each revision
one time to tune/bin/<commit>. CAND plays BASE from random openings of the 8moves_v3 book. Each
opening is played twice, with the colors reversed. The engines use 1 thread and no opening book.
By default the match is an SPRT: it stops when the test accepts H1 (CAND is better by ELO1 or
more) or H0 (CAND is not better by ELO0 or more). The match writes the games, the fastchess
events, and the output to tune/runs/<id>/, and adds one line to tune/ledger.tsv. Run
tune/install_tools.py first.
"""

import argparse
import time

from harness import (
    BIN,
    BOOK,
    FASTCHESS,
    TUNE,
    abnormal_endings,
    build_revision,
    default_concurrency,
    last_elo,
    last_score,
    log,
    new_run,
    require,
    run_fastchess,
    setup_logging,
)

LEDGER = TUNE / "ledger.tsv"
LEDGER_COLUMNS = [
    "date",
    "base",
    "cand",
    "tc",
    "sprt",
    "games",
    "wins",
    "losses",
    "draws",
    "elo",
    "elo_error",
    "llr",
    "result",
    "abnormal",
    "base_abnormal",
    "run",
    "note",
]


def parse_args() -> argparse.Namespace:
    """Parse the command line."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", help="the base revision")
    parser.add_argument("cand", help="the candidate revision")
    parser.add_argument("--tc", default="8+0.08", help="time control (default %(default)s)")
    parser.add_argument(
        "--concurrency",
        type=int,
        default=default_concurrency(),
        help="games at the same time (default: the number of CPUs minus 2)",
    )
    parser.add_argument("--elo0", type=float, default=0, help="SPRT H0 bound (default 0)")
    parser.add_argument("--elo1", type=float, default=10, help="SPRT H1 bound (default 10)")
    parser.add_argument("--alpha", type=float, default=0.05, help="SPRT alpha (default 0.05)")
    parser.add_argument("--beta", type=float, default=0.05, help="SPRT beta (default 0.05)")
    parser.add_argument(
        "--max-rounds",
        type=int,
        default=10000,
        help="game pairs before the SPRT stops with no result (default %(default)s)",
    )
    parser.add_argument("--games", type=int, help="play this number of games with no SPRT")
    parser.add_argument("--hash", type=int, default=16, help="Hash option in MB (default 16)")
    parser.add_argument("--note", default="", help="text for the ledger")
    return parser.parse_args()


def main() -> None:
    """Build both revisions, play the match, and add a line to the ledger."""
    setup_logging()
    args = parse_args()
    require(FASTCHESS, BOOK)
    base = build_revision(args.base)
    cand = build_revision(args.cand)
    run = new_run(f"{base[:7]}-{cand[:7]}")

    fastchess = [
        *("-engine", f"cmd={BIN / cand}", "args=uci", f"name=cand-{cand[:7]}"),
        *("-engine", f"cmd={BIN / base}", "args=uci", f"name=base-{base[:7]}"),
        *("-each", "proto=uci", f"tc={args.tc}", "option.Threads=1"),
        *(f"option.Hash={args.hash}", "option.OwnBook=false"),
        *("-openings", f"file={BOOK}", "format=pgn", "order=random"),
        *("-repeat", "-concurrency", str(args.concurrency), "-recover", "-ratinginterval", "20"),
        *("-pgnout", f"file={run / 'games.pgn'}", "-events", f"file={run / 'events.ndjson'}"),
    ]
    if args.games:
        fastchess += ["-rounds", str((args.games + 1) // 2)]
        sprt = "none"
    else:
        fastchess += [
            *("-rounds", str(args.max_rounds), "-sprt", f"elo0={args.elo0}", f"elo1={args.elo1}"),
            *(f"alpha={args.alpha}", f"beta={args.beta}", "model=logistic"),
        ]
        sprt = f"[{args.elo0:g},{args.elo1:g}]"

    log.info(
        "Run %s: cand %s (%s) vs base %s (%s), tc %s, sprt %s",
        run.name,
        args.cand,
        cand,
        args.base,
        base,
        args.tc,
        sprt,
    )
    status, output = run_fastchess(fastchess, run)

    # The numbers in the output are for CAND, the first engine.
    score = last_score(output)
    elo = last_elo(output)
    llr = next(
        (line.split()[1] for line in reversed(output.splitlines()) if line.startswith("LLR: ")),
        "",
    )
    if "H1 was accepted" in output:
        result = "H1"
    elif "H0 was accepted" in output:
        result = "H0"
    else:
        result = "error" if status else "done"
    abnormal = abnormal_endings(run / "games.pgn")
    cand_abnormal = abnormal.pop(f"cand-{cand[:7]}", 0)
    base_abnormal = sum(abnormal.values())

    row = {
        "date": time.strftime("%Y-%m-%dT%H:%M"),
        "base": base,
        "cand": cand,
        "tc": args.tc,
        "sprt": sprt,
        "games": score.games if score else 0,
        "wins": score.wins if score else 0,
        "losses": score.losses if score else 0,
        "draws": score.draws if score else 0,
        "elo": elo.value if elo else "",
        "elo_error": elo.error if elo else "",
        "llr": llr,
        "result": result,
        "abnormal": cand_abnormal,
        "base_abnormal": base_abnormal,
        "run": run.name,
        "note": args.note,
    }
    if not LEDGER.exists():
        LEDGER.write_text("\t".join(LEDGER_COLUMNS) + "\n")
    with LEDGER.open("a") as ledger:
        ledger.write("\t".join(str(row[column]) for column in LEDGER_COLUMNS) + "\n")
    log.info(
        "Result: %s, Elo %s +/- %s, %s games. Abnormal endings: %s lost by CAND, %s lost by BASE."
        " Ledger: tune/ledger.tsv",
        result,
        row["elo"] or "?",
        row["elo_error"] or "?",
        row["games"],
        cand_abnormal,
        base_abnormal,
    )


if __name__ == "__main__":
    main()
