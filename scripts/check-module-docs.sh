#!/bin/sh
# Checks that each Rust source file starts with a `//!` module doc comment.
# `make modules` runs this script. It checks tracked files only.
set -e

# Run from the repository root, so that the paths are correct.
cd "$(dirname "$0")/.."

files=$(git ls-files 'src/*.rs' 'common/src/*.rs' 'precompile/src/*.rs' 'benches/*.rs') || {
    echo "check-module-docs: git ls-files failed" >&2
    exit 1
}

missing=$(echo "$files" |
    while IFS= read -r file; do
        if ! head -n 1 "$file" | grep -q '^//!'; then
            echo "$file"
        fi
    done)

if [ -n "$missing" ]; then
    echo "$missing" | sed 's/^/no module doc (the first line must start with \/\/!): /' >&2
    exit 1
fi
echo "All source files have a module doc."
