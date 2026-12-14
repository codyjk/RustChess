#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Show the state of the latest SPRT match, or of the match given by its run id.

The script only reads the files that tune/sprt.py and fastchess write in tune/runs/<id>/, so it
uses little CPU and does not disturb a match. With --watch it shows the state again after each
interval. Stop it with Ctrl-C.
"""

import argparse
import json
import os
import re
import sys
import time
from dataclasses import dataclass, field
from datetime import datetime
from pathlib import Path

from harness import RUNS, TUNE, abnormal_endings

LEDGER = TUNE / "ledger.tsv"
SPARK = "▁▂▃▄▅▆▇█"
# A run whose output changed in this many seconds, and that has no ledger row, is running.
ACTIVE_SECONDS = 120
# The tail of the events file to read for the engine statistics.
EVENTS_TAIL_BYTES = 512 * 1024


@dataclass(slots=True)
class Report:
    """The match header and the last statistics in the fastchess output."""

    cand: str = ""
    base: str = ""
    tc: str = ""
    elo: str = ""
    elo_error: str = ""
    games: int = 0
    wins: int = 0
    losses: int = 0
    draws: int = 0
    llr: float | None = None
    bounds: tuple[float, float] = (-2.94, 2.94)
    sprt: tuple[str, str] | None = None
    llr_history: list[float] = field(default_factory=list)
    decision: str = ""


@dataclass(slots=True)
class EngineStats:
    """Totals over the last moves of one engine."""

    moves: int = 0
    depth: int = 0
    nodes: int = 0
    time_ms: int = 0


def ledger_rows() -> list[dict[str, str]]:
    """Return the rows of the ledger."""
    if not LEDGER.exists():
        return []
    header, *lines = LEDGER.read_text().splitlines() or [""]
    columns = header.split("\t")
    return [dict(zip(columns, line.split("\t"), strict=False)) for line in lines]


def latest_run() -> Path | None:
    """Return the run folder with the most recent output, or None."""
    runs = [run for run in RUNS.glob("2*") if (run / "output.txt").exists()]
    return max(runs, key=lambda run: (run / "output.txt").stat().st_mtime, default=None)


def parse_output(text: str) -> Report:
    """Return the match header, the last statistics, and the LLR after each report."""
    report = Report()
    for line in text.splitlines():
        if m := re.match(r"Results of (\S+) vs (\S+) \(([^,]+),", line):
            report.cand, report.base, report.tc = m.groups()
        elif m := re.match(r"Elo: ([^\s,]+) \+/- ([^\s,]+)", line):
            report.elo, report.elo_error = m.groups()
        elif m := re.match(r"Games: (\d+), Wins: (\d+), Losses: (\d+), Draws: (\d+)", line):
            report.games, report.wins, report.losses, report.draws = map(int, m.groups())
        elif m := re.match(r"LLR: (\S+) .*\((\S+), (\S+)\) \[(\S+), (\S+)\]", line):
            llr, low, high, elo0, elo1 = m.groups()
            report.llr = float(llr)
            report.bounds = (float(low), float(high))
            report.sprt = (elo0.rstrip(","), elo1)
            report.llr_history.append(report.llr)
        elif "H1 was accepted" in line or "H0 was accepted" in line:
            report.decision = "H1" if "H1" in line else "H0"
    return report


def parse_events(path: Path) -> tuple[int, int, dict[str, EngineStats]]:
    """Count the started and finished games, and the engine statistics of the last moves."""
    started = finished = 0
    with path.open() as events:
        for line in events:
            if '"game_started"' in line:
                started += 1
            elif '"game_finished"' in line:
                finished += 1
    per_engine: dict[str, EngineStats] = {}
    with path.open("rb") as events:
        events.seek(max(0, path.stat().st_size - EVENTS_TAIL_BYTES))
        # The first line can be a part of a line.
        for raw in events.read().splitlines()[1:]:
            if b'"event":"move"' not in raw:
                continue
            event = json.loads(raw)
            stats = per_engine.setdefault(event["engine"], EngineStats())
            stats.moves += 1
            stats.depth += event.get("depth") or 0
            stats.nodes += event.get("nodes") or 0
            stats.time_ms += event.get("time_ms") or 0
    return started, finished, per_engine


def llr_bar(llr: float, low: float, high: float, width: int = 40) -> str:
    """Draw the LLR between the H0 and H1 limits."""
    position = round((min(max(llr, low), high) - low) / (high - low) * width)
    zero = round(-low / (high - low) * width)
    cells = ["-"] * (width + 1)
    cells[zero] = "|"
    cells[position] = "#"
    return f"H0 {low:+.2f} [{''.join(cells)}] {high:+.2f} H1"


def sparkline(values: list[float], low: float, high: float, width: int = 72) -> str:
    """Draw the values between low and high, at most `width` characters wide."""
    if not values:
        return ""
    step = max(1, len(values) // width)
    levels = len(SPARK) - 1
    return "".join(
        SPARK[round((min(max(v, low), high) - low) / (high - low) * levels)]
        for v in values[::step][-width:]
    )


def run_lines(run: Path, rows: list[dict[str, str]]) -> list[str]:
    """Describe the state of one run."""
    output = run / "output.txt"
    report = parse_output(output.read_text(errors="replace"))
    age = time.time() - output.stat().st_mtime
    if any(row.get("run") == run.name for row in rows) or report.decision:
        state = "finished" + (f", {report.decision} accepted" if report.decision else "")
    elif age < ACTIVE_SECONDS:
        state = "running"
    else:
        state = f"stopped (no output for {age / 60:.0f} min)"
    lines = [f"Match {run.name}: {state}"]
    if report.cand:
        sprt = f", SPRT [{report.sprt[0]}, {report.sprt[1]}]" if report.sprt else ", fixed games"
        lines.append(f"  {report.cand} vs {report.base}, {report.tc}{sprt}")
    else:
        lines.append("  Waiting for the first report (fastchess reports every 20 games).")
    if report.games:
        # The run id starts with the start time, for example 20261213-131947.
        start = datetime.strptime(run.name[:15], "%Y%m%d-%H%M%S").astimezone().timestamp()
        minutes = (output.stat().st_mtime - start) / 60
        rate = report.games / minutes if minutes > 0 else 0
        lines += [
            f"  Games {report.games}: {report.wins} wins, {report.losses} losses,"
            f" {report.draws} draws ({rate:.1f} games/min)",
            f"  Elo   {report.elo} +/- {report.elo_error} (candidate minus base)",
        ]
    if report.llr is not None:
        low, high = report.bounds
        lines += [
            f"  LLR   {report.llr:+.2f}  {llr_bar(report.llr, low, high)}",
            f"  LLR history: {sparkline(report.llr_history, low, high)}",
        ]
    events = run / "events.ndjson"
    if events.exists():
        started, finished, per_engine = parse_events(events)
        if state == "running":
            lines.append(f"  Games in progress: {started - finished}")
        for engine, stats in sorted(per_engine.items()):
            if stats.moves:
                nps = stats.nodes / stats.time_ms * 1000 if stats.time_ms else 0
                lines.append(
                    f"  {engine}: depth {stats.depth / stats.moves:.1f},"
                    f" {stats.nodes / stats.moves / 1000:.0f}k nodes and"
                    f" {stats.time_ms / stats.moves:.0f} ms per move, {nps / 1e6:.2f}M nodes/s"
                    f" (last {stats.moves} moves)"
                )
    abnormal = abnormal_endings(run / "games.pgn")
    endings = ", ".join(f"{engine} {count}" for engine, count in sorted(abnormal.items()))
    lines.append(f"  Abnormal endings: {endings or 'none'}")
    return lines


def ledger_lines(rows: list[dict[str, str]]) -> list[str]:
    """Describe the last rows of the ledger."""
    lines = [
        "",
        "Latest ledger rows:",
        f"  {'date':16} {'cand':12} {'base':12} {'sprt':8} {'games':>5} {'elo':>16}"
        f" {'result':6} abnormal",
    ]
    for row in rows[-5:]:
        elo = f"{float(row['elo']):+.1f} +/- {float(row['elo_error']):.1f}"
        lines.append(
            f"  {row['date']:16} {row['cand']:12} {row['base']:12} {row['sprt']:8}"
            f" {row['games']:>5} {elo:>16} {row['result']:6} {row.get('abnormal', '?')}"
        )
    return lines


def show(run: Path | None) -> str:
    """Describe the run and the last ledger rows."""
    rows = ledger_rows()
    lines = run_lines(run, rows) if run else ["No match found in tune/runs/."]
    if rows:
        lines += ledger_lines(rows)
    return "\n".join(lines)


def main() -> None:
    """Show the state one time, or again after each interval."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", nargs="?", help="a run id in tune/runs/ (default: the latest)")
    parser.add_argument(
        "--watch", type=float, metavar="SECONDS", help="show the state again after each interval"
    )
    args = parser.parse_args()
    os.nice(10)
    run = RUNS / args.run if args.run else None
    if args.watch is None:
        print(show(run or latest_run()))
        return
    try:
        while True:
            text = show(run or latest_run())
            sys.stdout.write(
                f"\033[2J\033[H{text}\n\nRefresh every {args.watch:g} s. Press Ctrl-C to stop.\n"
            )
            sys.stdout.flush()
            time.sleep(args.watch)
    except KeyboardInterrupt:
        print()


if __name__ == "__main__":
    main()
