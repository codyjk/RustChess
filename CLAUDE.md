# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Build & Test Commands

```bash
make setup            # One-time: pinned toolchain, cargo tools, git hook
make install          # Build with native CPU opts + install (default target)
make build            # Release build only
make dev              # Fast dev build (unoptimized)
make test             # Run all tests (cargo test)
make bench            # criterion micro-benchmarks (cargo bench); `chess dev bench` is the search benchmark
make fmt              # nightly rustfmt (groups imports) + taplo
make lint             # rustfmt + taplo checks, clippy (workspace, default and all features), typos, em dash check, orphan and module doc checks
make modules          # Find .rs files that no module declares, or that have no //! doc
make rustdoc          # Build the API docs; fail on rustdoc warnings
make docs             # markdownlint + Vale (no em dashes) + local link check on the .md files
make links            # Check all links in the docs, including external links
make perft            # Perft depth 5 must equal 129421093
make perft-suite      # Published perft counts + independent rules oracle (move_generator/perft_tests.rs), release, ~2 min
make deps             # cargo machete (unused deps) + cargo deny (advisories, bans, licenses, sources); needs network
make pre-commit       # lint + test
make ci               # lint + rustdoc + docs + deps + test + perft (the CI check job)
make e2e              # Browser tests of `chess web` (tests/e2e, Playwright, headless Chromium); the CI e2e job
make profile          # samply CPU profile of `chess dev bench` (search and evaluation)
make coverage         # cargo-llvm-cov HTML report in target/llvm-cov/html
make mutants          # cargo-mutants on the diff from main (FILE=path for one file; slow)
make miri             # concurrent transposition table test under Miri; fails now (known data race)
make tune-setup       # One-time: build fastchess and download the opening book (git-ignored tune/ folders)
make sprt             # SPRT match of CAND (default HEAD) against BASE (default main) with fastchess
make sprt-status      # Live view of the latest match: score, LLR, engine speed, ledger (tune/status.py)
make gauntlet         # Rating estimate of CAND against Stockfish UCI_Elo levels (tune/gauntlet.py, tune/gauntlet.tsv)
```

The toolchain is pinned in `rust-toolchain.toml`. CI runs `.github/workflows/ci.yml`.

Run a single test: `cargo test alpha_beta_searcher::tests::test_alpha_beta_finds_winning_move`
Run a test module: `cargo test board::tests::`
Run with output: `cargo test -- --nocapture`

Build with instrumentation: `cargo build --release --features instrumentation`

## Architecture

Three-layer design separating generic search from chess-specific logic:

1. **`alpha_beta_searcher/`**: Game-agnostic alpha-beta search. It has iterative deepening, aspiration windows, quiescence search, and killer moves (thread-local). The transposition table is a fixed-size, lock-free `Vec<UnsafeCell<_>>`. Each bucket has a depth-preferred slot and an always-replace slot. Pruning: null move pruning, reverse futility pruning, futility pruning, late move reductions (logarithmic). Extensions: check extensions. Defines traits in `traits.rs`: `GameState`, `GameMove`, `MoveGenerator`, `Evaluator`, `MoveOrderer`. Tests use a Nim game implementation to validate the algorithm independently of chess.

2. **`chess_search/`**: Implements the generic search traits for chess. `implementation.rs` bridges the search algorithm to chess types. `move_orderer.rs` handles PV moves, MVV-LVA capture ordering, killer moves, history heuristic, and incremental move selection (pick-best).

3. **`board/` + `move_generator/`**: Board state with bitboard representation, `StateStack` for undo (apply/undo pattern avoids cloning during search), and magic bitboard move generation. `chess_move/` has an enum with variants: Standard, Castle, EnPassant, PawnPromotion, each implementing `ChessMoveEffect`.

### Other key modules

- **`diagnostics/`**: Leaf utility (no `crate::` imports). Any layer can call `MemoryProfiler`. Calls in hot paths (`Board::clone`, `MoveGenerator::new`) are behind `#[cfg(feature = "instrumentation")]`.
- **`precompile/`**: Build script (`build = "precompile/src/main.rs"`) generates Zobrist hash tables, magic bitboard lookup tables, and opening book at compile time. The random number generator has a fixed seed, so each build makes the same tables and the same bench node count.
- **`common/`**: `Bitboard` (u64 wrapper) and `Square` (u8 newtype) shared between engine and precompiler
- **`game/`**: Game loop with `InputSource`/`GameRenderer` trait abstractions for I/O modularity. `game/session.rs` runs games and switches modes. `Engine` has no terminal code: each move method also switches the turn and records the repetition hash. `GameRecord` (start FEN + UCI moves) rebuilds a game (`load_record`, `undo`), and `GameSnapshot` is a read-only view for UIs. The search clears the stop flag when it ends, so a stop that comes before the search starts still stops it.
- **`web/`**: Browser UI for `chess web`. `session.rs` owns one `Engine` on a worker thread. HTTP handlers send it commands on a channel. They read the published `GameState` (JSON), whose version goes up on each change. `server.rs` is a `tiny_http` server: `GET /api/state`, `POST /api/move|undo|new|stop`; it rejects other hosts and origins and non-JSON posts. `index.html` is the page (plain JavaScript, built in with `include_str!`). The server sends the legal moves, so the page has no chess rules. `GameState.debug` feeds the page's collapsed Debug panel: static eval, hash, settings, and a `SearchReport` of the last engine move.
- **`uci/`**: UCI protocol state machine for GUI integration. Options: `Hash`, `Threads`, `OwnBook`. One `Engine` lasts for the session, so the TT and the options stay between moves; `ucinewgame` clears the TT.
- **`tui/`**: ratatui-based terminal UI, colors customizable via `tui_colors.toml`
- **`evaluate/`**: Tapered evaluation. Terms: material and piece-square tables (separate MG/EG for all piece types). Pawn structure (passed/doubled/isolated/backward/connected). Piece activity (bishop pair, knight outposts, rook on open files/7th rank). Also king safety (pawn shield, open file penalty, knight attack units) and mobility (knights and bishops, from magic bitboards). Uses `LazyLock<Targets>` singleton for standalone eval; during search, shares `MoveGenerator::targets()` to avoid duplicate allocation.
- **`cli/`**: clap 4 commands: `play`, `watch`, `pvp`, `web`, `best-move`, `uci`, and `dev` (`perft`, `search-bench`, `bench`, `elo`, `puzzles`). Each command returns `anyhow::Result`, and `main` exits with code 1 on an error. The old command names are hidden aliases.
- **`tools/`**: the code for the `dev` commands (perft, search benchmark, Stockfish Elo, puzzle suite).

### Key patterns

- Parallel search at root level only, using Rayon. Conditional cloning (only when parallelizing with 10+ moves).
- `SmallVec<[ChessMove; 32]>` for move lists to avoid heap allocation in typical positions.
- `chess_position!` macro for creating board state from ASCII art in tests.
- `prelude.rs` re-exports common types: `Board`, `Color`, `Piece`, `ChessMove`, `Bitboard`, `Square`.

## Code Standards

- **Import order**: 3 groups with a blank line between them: std, then external crates, then local imports (`self::`, `super::`, `crate::` in one group). `make fmt` applies it with nightly rustfmt, and `make lint` checks it.
- **Lints**: `[workspace.lints]` in the root `Cargo.toml` adds extra rustc and clippy lints for all 3 packages. Do not use a self-named module file (`foo.rs` next to `foo/`); use `foo/mod.rs`.
- **Module structure**: `mod.rs` files contain only declarations/re-exports, no implementation
- **Module docstrings**: every `.rs` file starts with a `//!` doc comment. `make modules` checks it.
- **Doc sections**: a public function that returns `Result` needs a `# Errors` section, and one that can panic needs a `# Panics` section (clippy `missing_errors_doc`, `missing_panics_doc`). Put code names in backticks (clippy `doc_markdown`).
- **Max line width**: 100 characters. `make fmt` also wraps comments at 100 columns.
- **Edition**: 2024 (all 3 packages; `rustfmt.toml` uses the same edition)
- **Pre-commit hook**: `.githooks/pre-commit` runs `make lint`. `make setup` installs it.
- **Browser tests**: `tests/e2e` is a uv project with pytest and pytest-playwright, the one exception to the standard-library rule below. Give page elements `data-testid` or `data-*` hooks, and wait on `data-version`, not on fixed times.
- **Scripts**: write scripts in Python, not shell, unless shell is required (the git hook is a shell shim because git runs it directly). Each script is a PEP 723 script with the shebang `#!/usr/bin/env -S uv run --script` and only standard library imports. The root `pyproject.toml` holds the ruff and mypy settings and the dev tools (`uv sync`). Use type hints everywhere (mypy strict), Google docstrings, `argparse` for options, `pathlib`, `subprocess.run(..., check=True)`, dataclasses for records, `logging` for progress messages on stderr, and `print` only for data output. Shared code for `tune/` goes in `tune/harness.py`. `make fmt` formats with ruff, and `make lint` runs `ruff check` and `mypy`.

## Performance Testing

Always use release builds for performance measurement. Quick feedback loop:

```bash
make test perft
```

Use depth 4-5 for iteration; depth 6+ for final validation only. Position counts must match exactly after optimization changes (correctness check).

`chess dev bench` prints a node count signature (fixed positions, depth 10, 1 thread, empty TT for each position). A change that keeps the node count does not change how the engine plays. Put `Bench: <nodes>` in the commit message of each change to the search or the evaluation.

Elo changes need a match. `make sprt CAND=<rev>` plays the revision against `main` at `8+0.08` with 1 thread and no book, and stops when the SPRT accepts H1 (+10 Elo or more) or H0. `tune/sprt.py --help` lists the options (`--tc`, `--elo0`, `--elo1`, `--games`, `--concurrency`); `make sprt` passes them in `ARGS`. Each match adds a line to `tune/ledger.tsv`; commit that file. Merge an Elo change only when the SPRT accepts H1 and the `abnormal` column is 0. That column counts the candidate's time losses, illegal moves, and crashes; `base_abnormal` counts the base. Do not start cargo builds during a match, because the CPU load changes the engine timing.

Puzzle solve rates measure eval quality (not latency):

```bash
chess dev puzzles                # all tiers
chess dev puzzles --tier 1       # tactical only (depth 6, fast)
chess dev puzzles --tier 2       # BK strategic (depth 10)
chess dev puzzles --tier 3       # deep positional (depth 12, slow)
```
