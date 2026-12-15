//! Fixed search benchmark. Its total node count is a signature of the search behavior.
//!
//! The benchmark searches a fixed set of positions to a fixed depth, with one thread and an
//! empty transposition table for each position. Thus the node count is the same on each run and
//! on each machine. A change that keeps the node count does not change how the engine plays. A
//! change that alters the node count needs a match to measure its effect on strength. Put the
//! node count in the commit message of each change to the search or the evaluation.

use std::str::FromStr;
use std::time::{Duration, Instant};

use anyhow::anyhow;

use crate::alpha_beta_searcher::SearchContext;
use crate::board::Board;
use crate::chess_search::{clear_move_history, search_best_move};

/// Default search depth of the benchmark, in plies.
pub const DEFAULT_BENCH_DEPTH: u8 = 10;

/// The benchmark positions: openings, middlegames, and endgames.
const BENCH_POSITIONS: &[&str] = &[
    // Openings
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    "rnbqkb1r/1p2pppp/p2p1n2/8/3NP3/2N5/PPP2PPP/R1BQKB1R w KQkq - 0 6",
    "r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/3P1N2/PPP2PPP/RNBQK2R w KQkq - 0 5",
    // Middlegames (the standard perft test positions 2, 4, 5, and 6)
    "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
    "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
    "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
    "r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10",
    // Endgames (the first is perft test position 3)
    "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
    "1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1",
    "8/pp3k2/2p5/3p4/3P4/2P5/PP3K2/8 w - - 0 1",
    "8/k7/3p4/p2P1p2/P2P1P2/8/8/K7 w - - 0 1",
    "8/5pk1/6p1/3B4/8/5PK1/6P1/2b5 w - - 0 1",
];

/// The result of a benchmark run.
pub struct BenchResult {
    /// The FEN and the node count of each position, in benchmark order.
    pub positions: Vec<(&'static str, usize)>,
    /// The total search time. It does not include the time to clear the transposition table.
    pub elapsed: Duration,
}

impl BenchResult {
    /// The total node count of all positions. This value is the signature.
    pub fn total_nodes(&self) -> usize {
        self.positions.iter().map(|(_, nodes)| nodes).sum()
    }

    /// The search speed, in nodes per second.
    pub fn nodes_per_second(&self) -> u64 {
        let micros = self.elapsed.as_micros().max(1);
        (self.total_nodes() as u128 * 1_000_000 / micros) as u64
    }
}

/// Searches each benchmark position to `depth` plies, with one thread and an empty
/// transposition table for each position.
///
/// # Errors
///
/// Returns an error if `depth` is 0, if a benchmark FEN is not valid, or if a search fails.
pub fn run_bench(depth: u8) -> anyhow::Result<BenchResult> {
    if depth == 0 {
        return Err(anyhow!("bench depth must be 1 or more"));
    }
    let mut context = SearchContext::with_parallel(depth, false);
    let mut positions = Vec::with_capacity(BENCH_POSITIONS.len());
    let mut elapsed = Duration::ZERO;

    for &fen in BENCH_POSITIONS {
        let mut board =
            Board::from_str(fen).map_err(|e| anyhow!("invalid bench FEN {fen}: {e:?}"))?;
        // Clear the transposition table, the killer moves, the history, and the statistics, so
        // that the node count of a position does not depend on the positions before it.
        context.reset_stats();
        clear_move_history();

        let start = Instant::now();
        search_best_move(&mut context, &mut board)
            .map_err(|e| anyhow!("search failed in bench position {fen}: {e:?}"))?;
        elapsed += start.elapsed();

        positions.push((fen, context.searched_position_count()));
    }

    Ok(BenchResult { positions, elapsed })
}

/// Prints the result of a benchmark run. The last three lines have a fixed format for scripts.
pub fn print_bench(result: &BenchResult) {
    let count = result.positions.len();
    for (index, (fen, nodes)) in result.positions.iter().enumerate() {
        println!(
            "Position {:>2}/{count}: {nodes:>12} nodes  {fen}",
            index + 1
        );
    }
    println!();
    println!("Total time (ms) : {}", result.elapsed.as_millis());
    println!("Nodes searched  : {}", result.total_nodes());
    println!("Nodes/second    : {}", result.nodes_per_second());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bench_node_count_is_deterministic() {
        let first = run_bench(3).unwrap();
        let second = run_bench(3).unwrap();
        assert_eq!(first.positions.len(), BENCH_POSITIONS.len());
        assert!(first.positions.iter().all(|&(_, nodes)| nodes > 0));
        assert_eq!(first.positions, second.positions);
    }

    #[test]
    fn test_bench_rejects_depth_zero() {
        assert!(run_bench(0).is_err());
    }
}
