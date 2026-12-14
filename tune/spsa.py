#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Tune the search constants with SPSA (simultaneous perturbation stochastic approximation).

REV is built with `--features tune`, so that each constant in src/tunable is a UCI option. Each
iteration moves all constants at the same time by +c or -c (a random sign for each constant), and
plays game pairs between the two engines. Then it moves the constants toward the engine that
scored more. The step sizes follow the fishtest form:

    c_k = c_end * N^gamma / k^gamma
    a_k = r_end * c_end^2 * (A + N)^alpha / (A + k)^alpha
    theta += a_k / c_k * (wins - losses of the plus engine) * sign

The state goes to tune/runs/<id>-spsa/state.json after each iteration, and --resume DIR goes on
from it. history.tsv has the values after each iteration. At the end, test the new values with an
SPRT before you change the defaults in src/tunable/params.rs.
"""

import argparse
import json
import random
import re
import subprocess
from dataclasses import asdict, dataclass
from pathlib import Path

from harness import (
    BIN,
    BOOK,
    FASTCHESS,
    build_revision,
    default_concurrency,
    last_score,
    log,
    new_run,
    require,
    run_fastchess,
    setup_logging,
)

ALPHA = 0.602
GAMMA = 0.101
R_END = 0.002
# The final perturbation of a constant is this fraction of its range.
C_END_FRACTION = 1 / 20
# UCI options that are not search constants.
NOT_TUNABLE = frozenset({"Hash", "Threads", "OwnBook"})


@dataclass(frozen=True, slots=True)
class Tunable:
    """A spin option of the engine."""

    default: int
    low: int
    high: int

    @property
    def c_end(self) -> float:
        """The final perturbation."""
        return max(1.0, (self.high - self.low) * C_END_FRACTION)

    def clamp(self, value: float) -> float:
        """Limit the value to the range of the option."""
        return min(self.high, max(self.low, value))


@dataclass(slots=True)
class State:
    """The state of a run, saved after each iteration."""

    rev: str
    tc: str
    iterations: int
    k: int
    theta: dict[str, float]


def tunables(binary: Path) -> dict[str, Tunable]:
    """Read the spin options of the binary."""
    output = subprocess.run(
        [str(binary), "uci"],
        input="uci\nquit\n",
        capture_output=True,
        text=True,
        timeout=30,
        check=True,
    ).stdout
    pattern = r"option name (\S+) type spin default (-?\d+) min (-?\d+) max (-?\d+)"
    found = {
        name: Tunable(int(default), int(low), int(high))
        for name, default, low, high in re.findall(pattern, output)
        if name not in NOT_TUNABLE
    }
    if not found:
        raise SystemExit(f"{binary} has no tunable options: build it with --features tune")
    return found


def play(
    binary: Path,
    plus: dict[str, int],
    minus: dict[str, int],
    run: Path,
    pairs: int,
    args: argparse.Namespace,
) -> int:
    """Play game pairs between the plus and minus values. Return wins minus losses of plus."""

    def engine(name: str, values: dict[str, int]) -> list[str]:
        options = [f"option.{key}={value}" for key, value in values.items()]
        return ["-engine", f"cmd={binary}", "args=uci", f"name={name}", *options]

    _, output = run_fastchess(
        [
            *engine("plus", plus),
            *engine("minus", minus),
            *("-each", "proto=uci", f"tc={args.tc}", "option.Threads=1", "option.Hash=16"),
            "option.OwnBook=false",
            *("-openings", f"file={BOOK}", "format=pgn", "order=random"),
            *("-srand", str(random.randrange(1 << 31))),
            *("-rounds", str(pairs), "-games", "2", "-repeat"),
            *("-concurrency", str(args.concurrency), "-recover"),
        ],
        run,
        quiet=True,
    )
    score = last_score(output)
    if score is None:
        raise SystemExit(f"no result from fastchess; see {run / 'output.txt'}")
    return score.wins - score.losses


def parse_args() -> argparse.Namespace:
    """Parse the command line."""
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("rev", nargs="?", help="the revision to tune")
    parser.add_argument("--iterations", type=int, default=1500, help="iterations (1500)")
    parser.add_argument(
        "--concurrency",
        type=int,
        default=default_concurrency(),
        help="games at the same time (default: the number of CPUs minus 2)",
    )
    parser.add_argument(
        "--pairs", type=int, help="game pairs for each iteration (default: concurrency / 2)"
    )
    parser.add_argument("--tc", default="4+0.04", help="time control (default %(default)s)")
    parser.add_argument("--params", help="tune only these constants, separated by commas")
    parser.add_argument("--resume", type=Path, help="go on from the state in this run folder")
    args = parser.parse_args()
    if not args.rev and not args.resume:
        parser.error("give REV or --resume")
    return args


def start(args: argparse.Namespace) -> tuple[Path, State, dict[str, Tunable], Path]:
    """Build the binary, and make a new state or read the saved state."""
    if args.resume:
        run: Path = args.resume
        state = State(**json.loads((run / "state.json").read_text()))
        binary = BIN / build_revision(state.rev, "tune")
        return run, state, tunables(binary), binary
    binary = BIN / build_revision(args.rev, "tune")
    options = tunables(binary)
    names = args.params.split(",") if args.params else sorted(options)
    if unknown := sorted(set(names) - set(options)):
        raise SystemExit(f"unknown constants: {unknown}; the binary has {sorted(options)}")
    run = new_run(f"{binary.name[:7]}-spsa")
    state = State(
        args.rev,
        args.tc,
        args.iterations,
        0,
        {name: float(options[name].default) for name in names},
    )
    (run / "history.tsv").write_text("\t".join(["k", "result", *names]) + "\n")
    return run, state, options, binary


def main() -> None:
    """Run the SPSA iterations."""
    setup_logging()
    args = parse_args()
    require(FASTCHESS, BOOK)
    run, state, options, binary = start(args)
    args.tc = state.tc
    pairs = args.pairs or max(1, args.concurrency // 2)
    names = list(state.theta)
    log.info("SPSA run %s: %s, %d pairs at %s", run.name, names, pairs, state.tc)

    n = state.iterations
    big_a = 0.1 * n
    for k in range(state.k + 1, n + 1):
        signs = {name: random.choice((-1, 1)) for name in names}
        c_k = {name: options[name].c_end * n**GAMMA / k**GAMMA for name in names}
        plus, minus = {}, {}
        for name in names:
            option, value, delta = options[name], state.theta[name], c_k[name] * signs[name]
            plus[name] = round(option.clamp(value + delta))
            minus[name] = round(option.clamp(value - delta))
        result = play(binary, plus, minus, run, pairs, args)
        for name in names:
            option = options[name]
            a_k = R_END * option.c_end**2 * (big_a + n) ** ALPHA / (big_a + k) ** ALPHA
            step = a_k / c_k[name] * result * signs[name]
            state.theta[name] = option.clamp(state.theta[name] + step)
        state.k = k
        (run / "state.json").write_text(json.dumps(asdict(state), indent=2))
        with (run / "history.tsv").open("a") as history:
            values = [f"{state.theta[name]:.2f}" for name in names]
            history.write("\t".join([str(k), str(result), *values]) + "\n")
        if k % 10 == 0 or k == n:
            summary = ", ".join(f"{name}={state.theta[name]:.1f}" for name in names)
            log.info("iteration %d/%d: %s", k, n, summary)


if __name__ == "__main__":
    main()
