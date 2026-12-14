//! Developer tool commands: perft, search-bench, bench, elo, puzzles, and texel.

use anyhow::Result;
use chess::tools::alpha_beta_benchmark::{list_positions, run_alpha_beta_benchmark};
use chess::tools::bench::{DEFAULT_BENCH_DEPTH, print_bench, run_bench};
use chess::tools::position_counter::{CountPositionsStrategy, run_count_positions};
use chess::tools::puzzle_suite::run_puzzle_suite;
use chess::tools::stockfish_elo::determine_stockfish_elo;
use chess::tools::texel::{TexelOptions, run_texel};
use clap::Subcommand;

#[derive(Subcommand)]
pub(crate) enum DevCommand {
    /// Count the positions that move generation reaches, and report the time.
    ///
    /// The count at each depth is the sum of the legal moves at plies 1 to depth + 1, not
    /// standard perft. The total at depth 5 checks move generation.
    ///
    /// Use `--strategy alpha-beta` to count only the positions that alpha-beta search visits.
    Perft(PerftArgs),
    /// Run a quick alpha-beta search benchmark on a set of positions.
    ///
    /// The benchmark reports nodes per second, the transposition table hit rate, and other
    /// metrics.
    SearchBench(SearchBenchArgs),
    /// Search fixed positions to a fixed depth, and print the total node count.
    ///
    /// The search uses one thread and an empty transposition table for each position, so the
    /// node count is the same on each run. It is a signature of the search behavior: a change
    /// that does not alter it does not change how the engine plays.
    Bench(BenchArgs),
    /// Estimate the Elo rating of the engine with games against Stockfish.
    ///
    /// After each set of games, the Stockfish Elo goes up or down by 25, until the engine
    /// scores about 50%. Stockfish must be installed.
    Elo(EloArgs),
    /// Run the puzzle suite and report the solve rates.
    Puzzles(PuzzlesArgs),
    /// Tune the evaluation weights to game results (Texel tuning), and write `weights.rs`.
    ///
    /// The data file has one position on each line: `FEN;result;next_move`, with the result
    /// from White's point of view (1, 0.5, or 0). `tune/positions.py` writes it from match
    /// games.
    Texel(TexelArgs),
}

impl DevCommand {
    pub(crate) fn run(self) -> Result<()> {
        match self {
            DevCommand::Perft(args) => args.run(),
            DevCommand::SearchBench(args) => args.run(),
            DevCommand::Bench(args) => args.run(),
            DevCommand::Elo(args) => args.run(),
            DevCommand::Puzzles(args) => args.run(),
            DevCommand::Texel(args) => args.run(),
        }
    }
}

// Options for `dev perft`.
#[derive(clap::Args)]
pub(crate) struct PerftArgs {
    /// Search depth, in plies.
    #[arg(short, long, default_value_t = 4, value_parser = clap::value_parser!(u8).range(1..))]
    depth: u8,
    /// Counting strategy: all, or alpha-beta.
    #[arg(short, long, default_value = "all")]
    strategy: CountPositionsStrategy,
}

impl PerftArgs {
    pub(crate) fn run(self) -> Result<()> {
        run_count_positions(self.depth, self.strategy);
        Ok(())
    }
}

// Options for `dev search-bench`.
#[derive(clap::Args)]
pub(crate) struct SearchBenchArgs {
    /// Search depth, in plies.
    #[arg(short, long, default_value_t = 4, value_parser = clap::value_parser!(u8).range(1..))]
    depth: u8,
    /// Search the root moves in parallel.
    #[arg(short, long)]
    parallel: bool,
    /// Run only the positions whose index or name matches this value.
    #[arg(long)]
    position: Option<String>,
    /// List the benchmark positions, then exit.
    #[arg(long)]
    list: bool,
}

impl SearchBenchArgs {
    pub(crate) fn run(self) -> Result<()> {
        if self.list {
            println!("Available benchmark positions:");
            list_positions();
        } else {
            run_alpha_beta_benchmark(self.depth, self.parallel, self.position)?;
        }
        Ok(())
    }
}

// Options for `dev bench`.
#[derive(clap::Args)]
pub(crate) struct BenchArgs {
    /// Search depth, in plies. Compare node counts only at the same depth.
    #[arg(short, long, default_value_t = DEFAULT_BENCH_DEPTH,
          value_parser = clap::value_parser!(u8).range(1..))]
    depth: u8,
}

impl BenchArgs {
    pub(crate) fn run(self) -> Result<()> {
        print_bench(&run_bench(self.depth)?);
        Ok(())
    }
}

// Options for `dev elo`.
#[derive(clap::Args)]
pub(crate) struct EloArgs {
    /// Search depth of the engine, in plies.
    #[arg(short, long, default_value_t = 4, value_parser = clap::value_parser!(u8).range(1..))]
    depth: u8,
    /// Stockfish Elo for the first match.
    #[arg(short, long, default_value_t = 1320)]
    starting_elo: u32,
    /// Print progress to stdout, without the terminal UI.
    #[arg(long)]
    no_tui: bool,
    /// Time limit per move, in milliseconds.
    #[arg(short, long, default_value_t = 1000)]
    time_limit: u64,
}

impl EloArgs {
    pub(crate) fn run(self) -> Result<()> {
        determine_stockfish_elo(self.depth, self.starting_elo, self.no_tui, self.time_limit)
    }
}

// Options for `dev puzzles`.
#[derive(clap::Args)]
pub(crate) struct PuzzlesArgs {
    /// Run only one tier: 1 (tactical), 2 (strategic), or 3 (deep).
    #[arg(short, long, value_parser = clap::value_parser!(u8).range(1..=3))]
    tier: Option<u8>,
}

impl PuzzlesArgs {
    pub(crate) fn run(self) -> Result<()> {
        run_puzzle_suite(self.tier);
        Ok(())
    }
}

// Options for `dev texel`.
#[derive(clap::Args)]
pub(crate) struct TexelArgs {
    /// The data file: one `FEN;result;next_move` line for each position.
    #[arg(long)]
    data: std::path::PathBuf,
    /// The file to write the tuned weights to.
    #[arg(long, default_value = "src/evaluate/weights.rs")]
    out: std::path::PathBuf,
    /// The number of passes over the data.
    #[arg(long, default_value_t = 1000)]
    epochs: usize,
    /// The Adam learning rate, in centipawns.
    #[arg(long, default_value_t = 1.0)]
    learning_rate: f64,
    /// Use at most this many positions (0 means all).
    #[arg(long, default_value_t = 0)]
    limit: usize,
    /// Positions from other games. With this file, the tuner keeps the weights with the
    /// smallest error on it, and stops when that error does not improve.
    #[arg(long)]
    validation: Option<std::path::PathBuf>,
    /// The L2 regularization strength: each weight pays `l2 * (w - w0)^2` for its distance from
    /// its starting value `w0` (0 turns it off). The default had the smallest validation error on
    /// 7000 self-play games at depth 8.
    #[arg(long, default_value_t = 1e-9)]
    l2: f64,
}

impl TexelArgs {
    pub(crate) fn run(self) -> Result<()> {
        let options = TexelOptions {
            epochs: self.epochs,
            learning_rate: self.learning_rate,
            limit: self.limit,
            validation: self.validation,
            l2: self.l2,
        };
        run_texel(&self.data, &self.out, &options)
    }
}
