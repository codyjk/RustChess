#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Install the tools for the match scripts in git-ignored folders below tune/.

- fastchess (the match runner), built from a pinned release, in tune/tools/bin/
- the 8moves_v3 opening book (34,700 balanced openings) in tune/books/
- Stockfish, built from a pinned release, in tune/tools/bin/, for tune/gauntlet.py

If a tool is already installed, the script does not install it again.
"""

import argparse
import io
import os
import platform
import shutil
import subprocess
import urllib.request
import zipfile

from harness import BOOK, FASTCHESS, STOCKFISH, TUNE, check_stockfish, log, setup_logging

FASTCHESS_TAG = "v1.8.3-alpha"
STOCKFISH_TAG = "sf_17.1"
BOOK_URL = "https://raw.githubusercontent.com/official-stockfish/books/master/8moves_v3.pgn.zip"
SOURCES = TUNE / "tools/src"
JOBS = str(os.cpu_count() or 1)


def clone(url: str, tag: str, name: str) -> None:
    """Clone the tag of a git repository to tune/tools/src/<name>, if it is not there."""
    if not (SOURCES / name).exists():
        SOURCES.mkdir(parents=True, exist_ok=True)
        subprocess.run(
            ["git", "clone", "--quiet", "--depth", "1", "--branch", tag, url, str(SOURCES / name)],
            check=True,
        )


def install_fastchess() -> None:
    """Build fastchess."""
    if FASTCHESS.exists():
        log.info("fastchess: installed")
        return
    clone("https://github.com/Disservin/fastchess.git", FASTCHESS_TAG, "fastchess")
    source = SOURCES / "fastchess"
    subprocess.run(["make", "-C", str(source), "-j", JOBS], check=True, capture_output=True)
    FASTCHESS.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source / "fastchess", FASTCHESS)
    log.info("fastchess: built %s", FASTCHESS_TAG)


def install_book() -> None:
    """Download the opening book."""
    if BOOK.exists():
        log.info("book: installed (%s)", BOOK.relative_to(TUNE.parent))
        return
    with urllib.request.urlopen(BOOK_URL, timeout=60) as response:
        archive = zipfile.ZipFile(io.BytesIO(response.read()))
    BOOK.parent.mkdir(parents=True, exist_ok=True)
    archive.extract(BOOK.name, BOOK.parent)
    log.info("book: downloaded %s", BOOK.relative_to(TUNE.parent))


def install_stockfish() -> None:
    """Build Stockfish. The build downloads the neural network files, if they are not there."""
    if STOCKFISH.exists():
        log.info("stockfish: installed")
        return
    clone("https://github.com/official-stockfish/Stockfish.git", STOCKFISH_TAG, "stockfish")
    arch = (
        "apple-silicon"
        if (platform.system(), platform.machine()) == ("Darwin", "arm64")
        else "native"
    )
    source = SOURCES / "stockfish/src"
    # A clean build: object files from a build without the network files embed no network.
    subprocess.run(["make", "-C", str(source), "clean"], check=True, capture_output=True)
    subprocess.run(
        ["make", "-C", str(source), "-j", JOBS, "build", f"ARCH={arch}"],
        check=True,
        capture_output=True,
    )
    STOCKFISH.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source / "stockfish", STOCKFISH)
    # Stockfish reads the network files from its own folder if the embedded networks do not load.
    # With Apple clang 21 and link-time optimization, the embedded small network does not load.
    for network in source.glob("*.nnue"):
        shutil.copy2(network, STOCKFISH.parent)
    check_stockfish()
    log.info("stockfish: built %s", STOCKFISH_TAG)


def main() -> None:
    """Install each tool that is missing."""
    setup_logging()
    argparse.ArgumentParser(description=__doc__).parse_args()
    install_fastchess()
    install_book()
    install_stockfish()


if __name__ == "__main__":
    main()
