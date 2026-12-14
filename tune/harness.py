"""Shared code for the scripts in tune/: paths, engine builds, and fastchess runs."""

import logging
import os
import re
import shutil
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path

TUNE = Path(__file__).resolve().parent
ROOT = TUNE.parent
RUNS = TUNE / "runs"
BIN = TUNE / "bin"
FASTCHESS = TUNE / "tools/bin/fastchess"
STOCKFISH = TUNE / "tools/bin/stockfish"
BOOK = TUNE / "books/8moves_v3.pgn"
# All engine builds share one target folder, so the dependencies compile only one time.
TARGET = TUNE / "target"

log = logging.getLogger("tune")


def setup_logging() -> None:
    """Send the progress messages of a script to stderr, without a prefix."""
    logging.basicConfig(level=logging.INFO, format="%(message)s", stream=sys.stderr)


def default_concurrency() -> int:
    """Return the number of games to play at the same time: the number of CPUs minus 2."""
    cpus = os.cpu_count() or 1
    return cpus - 2 if cpus > 3 else 1


def require(*paths: Path) -> None:
    """Exit with a message if a tool or a book is missing."""
    for path in paths:
        if not path.exists():
            raise SystemExit(f"error: {path} is missing. Run tune/install_tools.py.")


def new_run(label: str) -> Path:
    """Make the folder tune/runs/<time>-<label> for the files of a run, and return it."""
    run = RUNS / f"{time.strftime('%Y%m%d-%H%M%S')}-{label}"
    run.mkdir(parents=True)
    return run


def git(*args: str) -> str:
    """Run git in the repository, and return its output without the final newline."""
    result = subprocess.run(["git", "-C", str(ROOT), *args], check=True, capture_output=True)
    return result.stdout.decode().strip()


def build_revision(rev: str, features: str = "") -> str:
    """Build the git revision REV to tune/bin/<commit>, if that file does not exist.

    Args:
        rev: a commit, a branch, or a tag.
        features: cargo features, separated by spaces. The binary is then
            tune/bin/<commit>-<features>.

    Returns:
        The file name of the binary in tune/bin/.
    """
    commit = git("rev-parse", "--verify", "--short=12", f"{rev}^{{commit}}")
    name = "-".join([commit, *features.split()])
    binary = BIN / name
    if binary.exists():
        return name

    log.info("Building %s (%s)...", rev, name)
    worktree = TUNE / "worktrees" / name
    subprocess.run(
        ["git", "-C", str(ROOT), "worktree", "remove", "--force", str(worktree)],
        check=False,
        capture_output=True,
    )
    git("worktree", "add", "--quiet", "--detach", str(worktree), commit)
    built = TARGET / "release/chess"
    try:
        # Remove the binary of the last build first: if cargo finds a build fresh, it does not
        # copy the binary again, and a failed build must not leave an old binary in place.
        built.unlink(missing_ok=True)
        command = ["cargo", "build", "--release", "--locked", "--quiet"]
        if features:
            command += ["--features", features]
        env = os.environ | {"RUSTFLAGS": "-C target-cpu=native", "CARGO_TARGET_DIR": str(TARGET)}
        build = subprocess.run(command, cwd=worktree, env=env, check=False)
        if build.returncode != 0 or not built.exists():
            raise SystemExit(f"error: the build of {rev} ({name}) failed.")
        BIN.mkdir(exist_ok=True)
        partial = binary.with_suffix(".tmp")
        shutil.copy2(built, partial)
        partial.replace(binary)
    finally:
        git("worktree", "remove", "--force", str(worktree))
    return name


@dataclass(frozen=True, slots=True)
class Score:
    """The result of a match, for the first engine."""

    games: int
    wins: int
    losses: int
    draws: int


@dataclass(frozen=True, slots=True)
class Elo:
    """An Elo difference and its error, as fastchess prints them (they can be "inf")."""

    value: str
    error: str

    @property
    def is_finite(self) -> bool:
        """Whether the difference and the error are numbers."""
        return all(re.fullmatch(r"-?[0-9.]+", x) for x in (self.value, self.error))


def last_score(output: str) -> Score | None:
    """Return the last score that fastchess printed, or None."""
    scores = re.findall(
        r"^Games: (\d+), Wins: (\d+), Losses: (\d+), Draws: (\d+)", output, re.MULTILINE
    )
    return Score(*map(int, scores[-1])) if scores else None


def last_elo(output: str) -> Elo | None:
    """Return the last Elo difference that fastchess printed, or None."""
    elos = re.findall(r"^Elo: ([^\s,]+) \+/- ([^\s,]+)", output, re.MULTILINE)
    return Elo(*elos[-1]) if elos else None


def run_fastchess(args: list[str], run: Path, *, quiet: bool = False) -> tuple[int, str]:
    """Run fastchess in the folder RUN, and save its output to RUN/output.txt.

    fastchess writes config.json to the current folder, so it runs in the run folder. The
    engines use 1 Rayon thread: engines made before the Threads option use the global pool.
    caffeinate keeps macOS awake, because a system sleep makes all running games lose on time.

    Args:
        args: the fastchess arguments.
        run: the run folder.
        quiet: if true, do not show the output. Otherwise show it, without the lines for each
            started and finished game.

    Returns:
        The exit code and the output of fastchess.
    """
    command = [str(FASTCHESS), *args]
    if shutil.which("caffeinate"):
        command = ["caffeinate", "-ims", *command]
    env = os.environ | {"RAYON_NUM_THREADS": "1"}
    lines = []
    with (
        (run / "output.txt").open("w") as output,
        subprocess.Popen(
            command, cwd=run, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
        ) as process,
    ):
        assert process.stdout is not None
        for line in process.stdout:
            output.write(line)
            output.flush()
            lines.append(line)
            if not quiet and not line.startswith(("Started game", "Finished game")):
                sys.stderr.write(line)
    return process.returncode, "".join(lines)


def abnormal_endings(pgn: Path) -> dict[str, int]:
    """Count the games that each engine lost by a time loss, an illegal move, or a crash.

    In a fastchess PGN, the Result tag comes before the Termination tag.
    """
    counts: dict[str, int] = {}
    if not pgn.exists():
        return counts
    white = black = result = ""
    for line in pgn.read_text(errors="replace").splitlines():
        tag, _, rest = line.partition(" ")
        value = rest.split('"')[1] if rest.count('"') >= 2 else ""
        match tag:
            case "[White":
                white = value
            case "[Black":
                black = value
            case "[Result":
                result = value
            case "[Termination" if value != "normal":
                loser = {"1-0": black, "0-1": white}.get(result, "?")
                counts[loser] = counts.get(loser, 0) + 1
    return counts


def check_stockfish() -> None:
    """Stop if Stockfish cannot search, for example because its network file did not load."""
    commands = "uci\nisready\nposition startpos\ngo depth 5\n"
    result = subprocess.run(
        [str(STOCKFISH)],
        input=commands,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
        cwd=TUNE,
    )
    if "bestmove" not in result.stdout:
        errors = [line for line in result.stdout.splitlines() if "ERROR" in line]
        raise SystemExit(
            f"{STOCKFISH} does not search: {' '.join(errors) or 'no bestmove'}\n"
            "Rebuild it: remove the file and run tune/install_tools.py."
        )
