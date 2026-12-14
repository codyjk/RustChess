#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Check that each Rust source file starts with a `//!` module doc comment.

`make modules` runs this script. It checks tracked files only.
"""

import argparse
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PATTERNS = ["src/*.rs", "common/src/*.rs", "precompile/src/*.rs", "benches/*.rs"]


def main() -> int:
    """Check each tracked source file. Return 1 if a file has no module doc."""
    argparse.ArgumentParser(description=__doc__).parse_args()
    files = subprocess.run(
        ["git", "-C", str(ROOT), "ls-files", *PATTERNS],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split()
    missing = [file for file in files if not (ROOT / file).read_text().startswith("//!")]
    if missing:
        for file in missing:
            print(f"no module doc (the first line must start with //!): {file}", file=sys.stderr)
        return 1
    print("All source files have a module doc.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
