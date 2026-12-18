# `chess`

[![CI](https://github.com/codyjk/RustChess/actions/workflows/ci.yml/badge.svg)](https://github.com/codyjk/RustChess/actions/workflows/ci.yml)

A high-performance chess engine written in Rust, using the classical [alpha-beta pruning](https://en.wikipedia.org/wiki/Alpha–beta_pruning) algorithm for best-move selection. The engine achieves ~264M positions/second in pure search and features UCI protocol support for integration with chess GUIs.

![Example of player playing against the engine](./chess.gif)

## Installation

Clone this repository, and then run:

```shell
make
```

Once installed, you can run the engine with `chess`, so long as you have the `chess` binary in your `PATH` (e.g. `export PATH="$PATH:$HOME/.cargo/bin"`).

## Usage

```console
$ chess --help
A classical chess engine implemented in Rust ♛

Usage: chess <COMMAND>

Commands:
  play       Play a game against the computer
  watch      Watch the computer play against itself
  pvp        Play a game against another human on this computer
  web        Play the computer in a web browser
  best-move  Print the best move for a position, in algebraic notation
  uci        Start UCI (Universal Chess Interface) mode for chess GUIs
  dev        Developer tools: perft, search benchmark, Elo estimate, and puzzles
  help       Print this message or the help of the given subcommand(s)

Options:
  -h, --help     Print help
  -V, --version  Print version
```

The `dev` command groups the developer tools:

```console
$ chess dev --help
Developer tools: perft, search benchmark, Elo estimate, and puzzles

Usage: chess dev <COMMAND>

Commands:
  perft         Count the positions that move generation reaches, and report the time
  search-bench  Run a quick alpha-beta search benchmark on a set of positions
  bench         Search fixed positions to a fixed depth, and print the total node count
  elo           Estimate the Elo rating of the engine with games against Stockfish
  puzzles       Run the puzzle suite and report the solve rates
  help          Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

Each command has its own help, for example `chess play --help`. The help shows the default value of each option.

The old command names (`calculate-best-move`, `count-positions`, `benchmark-alpha-beta`, `determine-stockfish-elo`, `solve-puzzles`) still work, but the help does not show them.

### Playing in a web browser

```console
chess web
```

This starts a local web server and opens the board in your default browser. Make moves by
clicking or by dragging the pieces. Buttons take back a move, make the engine move now, and
flip the board. A new game can start from any FEN position, with you as White, Black, or a random
side. The Debug panel is collapsed at first. It shows the FEN, the static evaluation, and
the engine settings. It also shows the depth, score, nodes, and speed of the last engine search.

The game stays on the server, so you can reload the page or open it in more tabs. Only this
computer can connect, unless you set `--host`. Stop the server with Ctrl-C. Run
`chess web --help` for the options, for example `--depth`, `--movetime`, `--color`, `--port`, and
`--no-open`.

### Starting from a custom position

You can start a game from any valid chess position by specifying it in FEN (Forsyth–Edwards Notation) format. For example:

```console
chess play --fen "rnbqkbnr/pp1ppppp/8/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2"
```

This starts a game from the Sicilian Defense position after 1.e4 c5 2.Nf3. The default starting position is used if no FEN is specified.

The `--fen` parameter is available for the `play`, `pvp`, `watch`, and `web` commands. Each command will validate the FEN string and ensure it represents a legal chess position before starting the game.

### Calculating the best move from a given position

There is also the option to calculate the best move from a given position. For example:

```console
$ chess best-move --fen "1Q6/8/8/8/8/k1K5/8/8 w - - 0 1"
Qb3#
```

This evaluates the position using the engine at a default `--depth` of `4`, and writes the result to `stdout` in algebraic notation.

### UCI Protocol Support

The engine supports the Universal Chess Interface (UCI) protocol, allowing it to integrate with external chess GUIs and online platforms:

```console
chess uci
```

This starts UCI mode, where the engine reads UCI commands from `stdin` and responds on `stdout`. You can use this with popular chess GUIs like Arena, cutechess-cli, or for integration with online platforms like lichess.

The engine has these UCI options:

| Option    | Type  | Default        | Description                                          |
| --------- | ----- | -------------- | ---------------------------------------------------- |
| `Hash`    | spin  | 64             | Size of the transposition table, in MB (1 to 4096).  |
| `Threads` | spin  | number of CPUs | Search threads. With 1, the search is sequential.    |
| `OwnBook` | check | true           | Use the built-in opening book.                       |

The transposition table stays between moves. The `ucinewgame` command clears it.

### Customizing TUI Colors

The TUI color scheme can be customized by creating a `tui_colors.toml` file in the current working directory. Edit this file to change colors without rebuilding:

```toml
# Light squares (traditional wheat/beige)
light_square = 240, 217, 181

# Dark squares (traditional sienna/brown)
dark_square = 181, 136, 99

# White pieces (traditional white)
piece_white = 255, 255, 255

# Black pieces (traditional dark gray/black)
piece_black = 50, 50, 50
```

Colors are specified as RGB values (0-255). If the file is missing or invalid, default colors are used. Changes take effect immediately on the next run - no rebuild required.

## Performance

### Throughput

On an M1 MacBook Pro, the engine achieves approximately 264 million positions per second in pure depth-first search.

```console
$ chess dev perft --depth 6
depth: 1, positions: 420, positions per second: 665610.1426307448
depth: 2, positions: 9322, positions per second: 42958525.34562212
depth: 3, positions: 206579, positions per second: 81234368.85568225
depth: 4, positions: 5070585, positions per second: 192060338.62353697
depth: 5, positions: 124064942, positions per second: 349045107.3455229
depth: 6, positions: 3317378318, positions per second: 262101541.1108804
total positions: 3446730166, total duration: 13.042077s, positions per second: 264277704.08041602

```

Builds with `--features instrumentation` also print the board clone and `MoveGenerator` creation counts.

This is a pure depth-first search of all possible positions - no pruning is applied.

### Search

In real games, the engine uses [alpha-beta pruning](https://en.wikipedia.org/wiki/Alpha–beta_pruning) to find the best move. Alpha-beta pruning uses the evaluation function to skip branches of the search tree. On an Apple M5, the engine searches about 1.7 million nodes per second on 1 thread.

The `dev bench` command is the search benchmark. It searches 12 fixed positions to depth 10, with 1 thread and an empty transposition table for each position:

```console
$ chess dev bench
Position  1/12:       121207 nodes  rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1
Position  2/12:       409898 nodes  rnbqkb1r/1p2pppp/p2p1n2/8/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6
Position  3/12:       635636 nodes  r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/3P1N2/PPP2PPP/RNBQK2R w KQkq - 0 5
Position  4/12:      1289858 nodes  r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1
Position  5/12:        96091 nodes  r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1
Position  6/12:        86153 nodes  rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8
Position  7/12:       345289 nodes  r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10
Position  8/12:       134802 nodes  8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1
Position  9/12:        76535 nodes  1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1
Position 10/12:        49449 nodes  8/pp3k2/2p5/3p4/3P4/2P5/PP3K2/8 w - - 0 1
Position 11/12:         2084 nodes  8/k7/3p4/p2P1p2/P2P1P2/8/8/K7 w - - 0 1
Position 12/12:        82535 nodes  8/5pk1/6p1/3B4/8/5PK1/6P1/2b5 w - - 0 1

Total time (ms) : 1605
Nodes searched  : 3329537
Nodes/second    : 2074092
```

The node count is the same on each run and on each build. If a change keeps the node count, the engine plays the same moves, and only the time can change. The time and the speed vary by hardware. For the best performance, use the release build. The `[profile.release]` section of [Cargo.toml](./Cargo.toml) sets its compiler optimizations.

The `dev search-bench` command shows the result for each position, and it can also use the parallel search:

```console
$ chess dev search-bench --depth 6
SEARCH_Position  1/12:       121207 nodes  rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1
Position  2/12:       409898 nodes  rnbqkb1r/1p2pppp/p2p1n2/8/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6
Position  3/12:       635636 nodes  r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/3P1N2/PPP2PPP/RNBQK2R w KQkq - 0 5
Position  4/12:      1289858 nodes  r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1
Position  5/12:        96091 nodes  r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1
Position  6/12:        86153 nodes  rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8
Position  7/12:       345289 nodes  r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10
Position  8/12:       134802 nodes  8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1
Position  9/12:        76535 nodes  1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1
Position 10/12:        49449 nodes  8/pp3k2/2p5/3p4/3P4/2P5/PP3K2/8 w - - 0 1
Position 11/12:         2084 nodes  8/k7/3p4/p2P1p2/P2P1P2/8/8/K7 w - - 0 1
Position 12/12:        82535 nodes  8/5pk1/6p1/3B4/8/5PK1/6P1/2b5 w - - 0 1

Total time (ms) : 1605
Nodes searched  : 3329537
Nodes/second    : 2074092
```

### Playing strength

Speed does not show how well the engine plays. A match between two builds does. `make sprt` plays a candidate build against `main` with [fastchess](https://github.com/Disservin/fastchess). It stops when a sequential probability ratio test (SPRT) shows whether the candidate is stronger. [`tune/ledger.tsv`](./tune/ledger.tsv) records each result. [Measuring Playing Strength](./CONTRIBUTING.md#measuring-playing-strength) tells how to run a match.

To estimate the absolute rating, use the `dev elo` command. It plays games against Stockfish, which must be installed. After each set of games, the Stockfish Elo goes up or down by 25, until the engine scores about 50%. Then the command reports the rating.

```sh
chess dev elo --depth 6 --starting-elo 2000
```

## Implementation details

The engine employs a sophisticated combination of algorithms and optimizations to achieve high performance:

* **[Bitboard representation](common/src/bitboard/bitboard.rs)** with [magic bitboards](src/move_generator/magic_table.rs) for sliding pieces (rooks, bishops, queens) enables O(1) attack generation via precomputed lookup tables. The board state uses 64-bit integers for efficient bitwise operations and newtype-wrapped u8 indices for type-safe square indexing.
* **[Alpha-beta search](src/alpha_beta_searcher/search.rs)** with iterative deepening, aspiration windows, and quiescence search. Iterative deepening searches at increasing depths (1..target), using transposition table results to improve move ordering at each level. Aspiration windows narrow the search window around the previous depth's score to reduce nodes. Quiescence search extends beyond the nominal depth for tactical moves to avoid the horizon effect.
* **Pruning** makes the search tree much smaller:
  * Null move pruning: the engine skips a turn to find positions that are too good to search.
  * Reverse futility pruning: at shallow depths, the engine prunes a node when the static evaluation is far above the bound.
  * Futility pruning: the engine skips quiet moves that cannot reach the bound.
  * Late move reductions with logarithmic scaling: the engine searches later moves at a lower depth.
* **Check extensions** extend search depth by 1 ply when in check, preventing the horizon effect from hiding tactical sequences.
* **[Transposition tables](src/alpha_beta_searcher/transposition_table.rs)** cache position evaluations by [Zobrist hash](./precompile/src/zobrist/mod.rs), so the search does not evaluate a transposed position again. The table has a fixed size (64MB default) and needs no locks. Each bucket has two slots: one depth-preferred slot and one always-replace slot. Each entry stores the score, depth, bound type (exact, upper, or lower), and the best move for move ordering.
* **Move ordering** puts the moves that most often cause cutoffs first:
  * The principal variation move from the transposition table.
  * [Killer moves](src/alpha_beta_searcher/killer_moves.rs), in thread-local storage, so threads do not wait for locks.
  * Captures in MVV-LVA order (Most Valuable Victim, Least Valuable Attacker).
  * Quiet moves by the history heuristic.

  Interior nodes select the next best move only when the search needs it (pick-best). A full sort would also sort the moves that a beta cutoff skips.
* **Parallel search** with thread-local killer move storage enables lock-free parallelization at the root level. [Move generation](src/move_generator/generator.rs) uses conditional cloning (only when parallelizing) and MoveGenerator sharing to minimize allocations.
* **[Zobrist hashing](./precompile/src/zobrist/mod.rs)**: the [precompile](./precompile/src/main.rs) build script generates the hash tables at compile time. The engine updates the position hash after each move, so hash lookups are fast.
* **[Tapered evaluation](src/evaluate/evaluation.rs)** blends middlegame and endgame scores by the remaining material (phase 0-24). It scores these features:
  * Material values and piece-square tables (separate middlegame and endgame tables for all 6 piece types).
  * Pawn structure: passed, doubled, isolated, backward, and connected pawns.
  * Piece activity: bishop pair, knight outposts, and rooks on open files and on the 7th rank.
  * King safety: pawn shield, open file penalties, and knight attack units.
  * Mobility of knights and bishops, from magic bitboard lookups.
* **Generic trait-based architecture**: the alpha-beta algorithm is a game-agnostic search that uses Rust traits. This keeps the search logic separate from the chess code, and lets the tests check the search on a simpler game.
* **[Simple TUI](src/tui/app.rs)** built with ratatui and crossterm provides real-time game visualization with customizable colors. [UCI protocol support](src/uci/mod.rs) enables integration with external chess GUIs and online platforms like lichess.

## Codebase structure

```text
RustChess/
├── benches/              # criterion micro-benchmarks
├── common/              # Shared code between engine and precompiler
│   └── src/bitboard/      # Bitboard and Square types
├── precompile/            # Build-time code generation
│   ├── src/zobrist/      # Zobrist hash table generation
│   ├── src/magic/        # Magic bitboard calculation
│   └── src/book/         # Opening book generation
├── src/                   # Main engine implementation
│   ├── prelude.rs         # Common type re-exports
│   ├── alpha_beta_searcher/  # Generic search algorithm
│   ├── chess_search/      # Chess-specific search implementations
│   ├── board/            # Board state representation
│   ├── chess_move/       # Move types and application
│   ├── move_generator/   # Legal move generation
│   ├── evaluate/         # Position evaluation
│   ├── game/             # Game loop and engine coordination
│   ├── book/             # Opening book lookup
│   ├── input_handler/    # Move input parsing
│   ├── cli/              # Command-line interface
│   ├── tools/            # Developer tools (perft, benchmarks, Elo, puzzles)
│   ├── uci/              # UCI protocol implementation
│   ├── tui/              # Terminal user interface
│   ├── web/              # Web UI: HTTP server, game session, and browser page
│   └── diagnostics/      # Memory profiling and diagnostics
├── tests/e2e/             # Browser tests of the web UI (Playwright)
└── tune/                  # Elo match scripts (SPRT with fastchess) and the result ledger
```

**Key directories:**

* [`common`](./common) - Shared types between engine and precompiler: [`Bitboard`](./common/src/bitboard/bitboard.rs) (64-bit integer for sets of squares) and [`Square`](./common/src/bitboard/square.rs) (newtype-wrapped u8 for individual squares).

* [`precompile`](./precompile) - Build-time code generation: [`ZobristHashTable`](./precompile/src/zobrist/mod.rs) tables and [magic bitboard](./precompile/src/magic/find_magics.rs) calculation (see [this](https://www.chessprogramming.org/Magic_Bitboards) for background).

* [`src`](./src) - Main engine implementation:
  * [`prelude`](./src/prelude.rs) - Common types re-exported for convenience (`Board`, `Color`, `Piece`, `ChessMove`, `Bitboard`, `Square`)
  * [`alpha_beta_searcher`](./src/alpha_beta_searcher/mod.rs) - Generic alpha-beta search algorithm, independent of chess
  * [`chess_search`](./src/chess_search/mod.rs) - Chess-specific trait implementations for the search algorithm
  * [`board`](./src/board/mod.rs) - Chess board state representation, FEN parsing and serialization, including newtype wrappers (`CastleRights`, `HalfmoveClock`, `FullmoveNumber`) and state management (`StateStack`)
  * [`chess_move`](./src/chess_move/mod.rs) - Chess move types and application logic
  * [`move_generator`](./src/move_generator/mod.rs) - Chess move generation with magic bitboards, and check, checkmate, and game ending rules
  * [`evaluate`](./src/evaluate/mod.rs) - Tapered position evaluation (material, piece-square tables, pawn structure, piece activity, king safety, mobility)
  * [`game`](./src/game/mod.rs) - Game loop and engine coordination, with separate `InputSource` and `GameRenderer` traits for modularity
  * [`book`](./src/book/mod.rs) - Opening book lookup for move suggestions
  * [`input_handler`](./src/input_handler/mod.rs) - Move input parsing (coordinate and algebraic notation)
  * [`cli`](./src/cli/mod.rs) - Command-line interface (clap 4)
  * [`tools`](./src/tools/mod.rs) - Developer tools that the `chess dev` commands run
  * [`uci`](./src/uci/mod.rs) - UCI protocol implementation for GUI integration
  * [`tui`](./src/tui/mod.rs) - Terminal user interface with ratatui
  * [`web`](./src/web/mod.rs) - Web UI: a local HTTP server, the game on an engine thread, and the browser page
  * [`diagnostics`](./src/diagnostics/mod.rs) - Memory profiling and performance diagnostics

## Contributing

For information on development setup, architecture, code standards, and profiling/optimization workflows, see [CONTRIBUTING.md](./CONTRIBUTING.md).
