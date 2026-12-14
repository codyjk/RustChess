#!/usr/bin/env python3
"""Show the state of the latest SPRT match, or of the match given by its run id.

Usage: tune/status.py [RUN_ID] [--watch SECONDS]

The script only reads the files that tune/sprt.sh and fastchess write in tune/runs/<id>/, so it
uses little CPU and does not disturb a match. With --watch it shows the state again after each
interval. Stop it with Ctrl-C.
"""

import json
import os
import re
import sys
import time
from datetime import datetime
from pathlib import Path
from typing import Any

TUNE = Path(__file__).resolve().parent
RUNS = TUNE / "runs"
LEDGER = TUNE / "ledger.tsv"
SPARK = "▁▂▃▄▅▆▇█"
# A run whose output changed in this many seconds, and that has no ledger row, is running.
ACTIVE_SECONDS = 120
# The tail of the events file to read for the engine statistics.
EVENTS_TAIL_BYTES = 512 * 1024


def ledger_rows():
    if not LEDGER.exists():
        return []
    lines = LEDGER.read_text().splitlines()
    if not lines:
        return []
    header = lines[0].split("\t")
    return [dict(zip(header, line.split("\t"))) for line in lines[1:]]


def latest_run():
    runs = [p for p in RUNS.glob("2*") if (p / "output.txt").exists()]
    return max(runs, key=lambda p: (p / "output.txt").stat().st_mtime) if runs else None


def parse_output(text):
    """Return the match header, the last statistics, and the LLR after each report."""
    info: dict[str, Any] = {"llr_history": []}
    for line in text.splitlines():
        if m := re.match(r"Results of (\S+) vs (\S+) \(([^,]+),", line):
            info["cand"], info["base"], info["tc"] = m.groups()
        elif m := re.match(r"Elo: ([^\s,]+) \+/- ([^\s,]+)", line):
            info["elo"], info["elo_error"] = m.groups()
        elif m := re.match(r"Games: (\d+), Wins: (\d+), Losses: (\d+), Draws: (\d+)", line):
            info["games"], info["wins"], info["losses"], info["draws"] = map(int, m.groups())
        elif m := re.match(r"LLR: (\S+) .*\((\S+), (\S+)\) \[(\S+), (\S+)\]", line):
            llr, low, high, elo0, elo1 = m.groups()
            info["llr"] = float(llr)
            info["bounds"] = (float(low), float(high))
            info["sprt"] = (elo0.rstrip(","), elo1)
            info["llr_history"].append(float(llr))
        elif "H1 was accepted" in line or "H0 was accepted" in line:
            info["decision"] = "H1" if "H1" in line else "H0"
    return info


def parse_events(path):
    """Count the started and finished games, and the engine statistics of the last moves."""
    started = finished = 0
    with path.open() as f:
        for line in f:
            if '"game_started"' in line:
                started += 1
            elif '"game_finished"' in line:
                finished += 1
    # The engine statistics come from the last moves in the file.
    per_engine = {}
    with path.open("rb") as f:
        f.seek(max(0, path.stat().st_size - EVENTS_TAIL_BYTES))
        for raw in f.read().splitlines()[1:]:
            if b'"event":"move"' not in raw:
                continue
            event = json.loads(raw)
            stats = per_engine.setdefault(event["engine"], [0, 0, 0, 0])
            stats[0] += 1
            stats[1] += event.get("depth") or 0
            stats[2] += event.get("nodes") or 0
            stats[3] += event.get("time_ms") or 0
    return started, finished, per_engine


def abnormal_by_engine(run):
    """Count the games that each engine lost by a time loss, an illegal move, or a crash."""
    counts = {}
    pgn = run / "games.pgn"
    if not pgn.exists():
        return counts
    white = black = result = ""
    for line in pgn.read_text(errors="replace").splitlines():
        if line.startswith("[White "):
            white = line.split('"')[1]
        elif line.startswith("[Black "):
            black = line.split('"')[1]
        elif line.startswith("[Result "):
            result = line.split('"')[1]
        elif line.startswith("[Termination ") and line.split('"')[1] != "normal":
            loser = black if result == "1-0" else white if result == "0-1" else "?"
            counts[loser] = counts.get(loser, 0) + 1
    return counts


def llr_bar(llr, low, high, width=40):
    position = round((min(max(llr, low), high) - low) / (high - low) * width)
    zero = round(-low / (high - low) * width)
    cells = ["-"] * (width + 1)
    cells[zero] = "|"
    cells[position] = "#"
    return f"H0 {low:+.2f} [{''.join(cells)}] {high:+.2f} H1"


def sparkline(values, low, high, width=72):
    if not values:
        return ""
    step = max(1, len(values) // width)
    sampled = values[::step][-width:]
    levels = len(SPARK) - 1
    return "".join(
        SPARK[round((min(max(v, low), high) - low) / (high - low) * levels)] for v in sampled
    )


def show(run):
    rows = ledger_rows()
    lines = []
    if run is None:
        lines.append("No match found in tune/runs/.")
    else:
        output = run / "output.txt"
        info = parse_output(output.read_text(errors="replace"))
        age = time.time() - output.stat().st_mtime
        in_ledger = any(row.get("run") == run.name for row in rows)
        if in_ledger or "decision" in info:
            state = "finished" + (f", {info['decision']} accepted" if "decision" in info else "")
        elif age < ACTIVE_SECONDS:
            state = "running"
        else:
            state = f"stopped (no output for {age / 60:.0f} min)"
        # The run id starts with the start time, for example 20261213-131947.
        start = datetime.strptime(run.name[:15], "%Y%m%d-%H%M%S").timestamp()
        minutes = (output.stat().st_mtime - start) / 60
        sprt = info.get("sprt")
        lines.append(f"Match {run.name}: {state}")
        if "cand" in info:
            lines.append(
                f"  {info['cand']} vs {info['base']}, {info['tc']}"
                + (f", SPRT [{sprt[0]}, {sprt[1]}]" if sprt else ", fixed games")
            )
        else:
            lines.append("  Waiting for the first report (fastchess reports every 20 games).")
        if "games" in info:
            rate = info["games"] / minutes if minutes > 0 else 0
            lines.append(
                f"  Games {info['games']}: {info['wins']} wins, {info['losses']} losses,"
                f" {info['draws']} draws ({rate:.1f} games/min)"
            )
            lines.append(f"  Elo   {info['elo']} +/- {info['elo_error']} (candidate minus base)")
        if "llr" in info:
            low, high = info["bounds"]
            lines.append(f"  LLR   {info['llr']:+.2f}  {llr_bar(info['llr'], low, high)}")
            lines.append(f"  LLR history: {sparkline(info['llr_history'], low, high)}")
        events = run / "events.ndjson"
        if events.exists():
            started, finished, per_engine = parse_events(events)
            if state == "running":
                lines.append(f"  Games in progress: {started - finished}")
            for engine, (moves, depth, nodes, time_ms) in sorted(per_engine.items()):
                if moves:
                    nps = nodes / time_ms * 1000 if time_ms else 0
                    lines.append(
                        f"  {engine}: depth {depth / moves:.1f}, {nodes / moves / 1000:.0f}k"
                        f" nodes and {time_ms / moves:.0f} ms per move, {nps / 1e6:.2f}M nodes/s"
                        f" (last {moves} moves)"
                    )
        abnormal = abnormal_by_engine(run)
        lines.append(
            "  Abnormal endings: "
            + (", ".join(f"{k} {v}" for k, v in sorted(abnormal.items())) or "none")
        )
    if rows:
        lines.append("")
        lines.append("Latest ledger rows:")
        lines.append(f"  {'date':16} {'cand':12} {'base':12} {'sprt':8} {'games':>5}"
                     f" {'elo':>16} {'result':6} abnormal")
        for row in rows[-5:]:
            elo = f"{float(row['elo']):+.1f} +/- {float(row['elo_error']):.1f}"
            lines.append(
                f"  {row['date']:16} {row['cand']:12} {row['base']:12} {row['sprt']:8}"
                f" {row['games']:>5} {elo:>16} {row['result']:6} {row.get('abnormal', '?')}"
            )
    return "\n".join(lines)


def main():
    args = sys.argv[1:]
    interval = None
    if "--watch" in args:
        i = args.index("--watch")
        interval = float(args[i + 1]) if i + 1 < len(args) else 10.0
        del args[i : i + 2]
    run = RUNS / args[0] if args else None
    try:
        while True:
            text = show(run or latest_run())
            if interval is None:
                print(text)
                return
            sys.stdout.write("\033[2J\033[H" + text + f"\n\nRefresh every {interval:g} s."
                             " Press Ctrl-C to stop.\n")
            sys.stdout.flush()
            time.sleep(interval)
    except KeyboardInterrupt:
        print()


if __name__ == "__main__":
    os.nice(10)
    main()
