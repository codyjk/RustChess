#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Find Rust source files that no module declares ("orphans").

The compiler ignores these files, so their code and tests never run. `make modules` runs this
script.

The project uses only the mod.rs layout (the clippy lint self_named_module_files enforces it).
So the script knows the parent of each file:
- src/b.rs and src/a/mod.rs are declared in src/lib.rs or src/main.rs.
- src/a/b.rs and src/a/b/mod.rs are declared in src/a/mod.rs.

Limits. The script reads each parent file line by line, so:
- It does not support #[path]. It fails if any source file uses #[path].
- It accepts a `mod x;` line inside a /* */ block comment.
- It accepts a `mod x;` line inside an inline `mod y { ... }` block.
- It does not check benches/ or src/bin/.
"""

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE_ROOTS = [ROOT / "src", ROOT / "common/src", ROOT / "precompile/src"]
CRATE_ROOTS = {"lib.rs", "main.rs"}


def declaration(name: str) -> re.Pattern[str]:
    """Return a pattern for a line that declares the module NAME."""
    return re.compile(
        r"^\s*(#\[[^]]*\]\s*)*(pub(\([^)]*\))?\s+)?mod\s+(r#)?" + re.escape(name) + r"\s*;",
        re.MULTILINE,
    )


def parents(file: Path, root: Path) -> tuple[str, list[Path]]:
    """Return the module name of the file, and the files that can declare it."""
    if file.name == "mod.rs":
        name, folder = file.parent.name, file.parent.parent
    else:
        name, folder = file.stem, file.parent
    if folder == root:
        return name, [root / crate_root for crate_root in sorted(CRATE_ROOTS)]
    return name, [folder / "mod.rs"]


def orphans(root: Path) -> list[str]:
    """Return a message for each orphan in the source root."""
    messages = []
    for file in sorted(root.rglob("*.rs")):
        if file.parent == root and file.name in CRATE_ROOTS:
            continue
        name, candidates = parents(file, root)
        pattern = declaration(name)
        if not any(p.exists() and pattern.search(p.read_text()) for p in candidates):
            where = " ".join(str(p.relative_to(ROOT)) for p in candidates)
            messages.append(f"orphan: {file.relative_to(ROOT)} (not declared in {where})")
    return messages


def main() -> int:
    """Check each source root. Return 1 if there is an orphan."""
    argparse.ArgumentParser(description=__doc__).parse_args()
    for root in SOURCE_ROOTS:
        if not root.is_dir():
            sys.exit(f"check_orphans: missing folder {root.relative_to(ROOT)}")
    path_attributes = [
        f"{file.relative_to(ROOT)}: {line.strip()}"
        for root in SOURCE_ROOTS
        for file in sorted(root.rglob("*.rs"))
        for line in file.read_text().splitlines()
        if "#[path" in line
    ]
    if path_attributes:
        print("\n".join(path_attributes), file=sys.stderr)
        sys.exit("check_orphans: #[path] is not supported (see the lines above)")
    messages = [message for root in SOURCE_ROOTS for message in orphans(root)]
    if messages:
        print("\n".join(messages), file=sys.stderr)
        return 1
    print("No orphan modules.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
