//! CLI command implementations.

pub(crate) trait Command {
    fn execute(self);
}

pub(crate) mod benchmark_alpha_beta;
pub(crate) mod calculate_best_move;
pub(crate) mod count_positions;
pub(crate) mod determine_stockfish_elo;
pub(crate) mod play;
pub(crate) mod pvp;
pub(crate) mod solve_puzzles;
pub(crate) mod uci;
pub(crate) mod watch;

// Shared utilities for commands
pub(crate) mod util;
