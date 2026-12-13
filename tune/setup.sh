#!/usr/bin/env bash
# Installs the tools for tune/sprt.sh in git-ignored folders below tune/:
#   - fastchess (the match runner), built from a pinned release, in tune/tools/bin/
#   - the 8moves_v3 opening book (34,700 balanced openings) in tune/books/
# If a tool is already installed, the script does not install it again.
set -euo pipefail

FASTCHESS_TAG=v1.8.3-alpha
BOOK_URL=https://raw.githubusercontent.com/official-stockfish/books/master/8moves_v3.pgn.zip

TUNE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$TUNE/tools/src" "$TUNE/tools/bin" "$TUNE/books"

if [[ -x $TUNE/tools/bin/fastchess ]]; then
    echo "fastchess: installed ($("$TUNE/tools/bin/fastchess" -version | head -n 1))"
else
    src=$TUNE/tools/src/fastchess
    rm -rf "$src"
    git clone --quiet --depth 1 --branch "$FASTCHESS_TAG" \
        https://github.com/Disservin/fastchess.git "$src"
    make -C "$src" -j "$(getconf _NPROCESSORS_ONLN)" >/dev/null
    cp "$src/fastchess" "$TUNE/tools/bin/fastchess"
    echo "fastchess: built $FASTCHESS_TAG"
fi

if [[ -f $TUNE/books/8moves_v3.pgn ]]; then
    echo "book: installed (tune/books/8moves_v3.pgn)"
else
    curl --fail --silent --show-error --location -o "$TUNE/books/8moves_v3.pgn.zip" "$BOOK_URL"
    unzip -o -q "$TUNE/books/8moves_v3.pgn.zip" -d "$TUNE/books"
    echo "book: downloaded tune/books/8moves_v3.pgn"
fi
