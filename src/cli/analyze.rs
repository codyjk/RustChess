//! Analysis command: best-move.

use anyhow::{Context, Result, bail};
use chess::board::Board;
use chess::game::engine::{Engine, EngineConfig};

// Options for `best-move`.
#[derive(clap::Args)]
pub(crate) struct BestMoveArgs {
    /// Search depth, in plies.
    #[arg(short, long, default_value_t = 4, value_parser = clap::value_parser!(u8).range(1..))]
    depth: u8,
    /// Position to analyze, in FEN notation.
    #[arg(long = "fen", value_name = "FEN")]
    starting_position: Board,
}

impl BestMoveArgs {
    pub(crate) fn run(self) -> Result<()> {
        let config = EngineConfig {
            search_depth: self.depth,
            starting_position: self.starting_position,
        };
        let mut engine = Engine::with_config(config);

        let valid_moves = engine.get_valid_moves();
        if valid_moves.is_empty() {
            bail!("there are no valid moves in the given position");
        }

        let best_move = engine
            .get_best_move()
            .context("failed to calculate the best move")?;
        let algebraic_move = valid_moves
            .iter()
            .find_map(|(chess_move, algebraic_notation)| {
                (chess_move == &best_move).then_some(algebraic_notation.as_str())
            })
            .expect("best move should be in valid moves");
        println!("{algebraic_move}");
        Ok(())
    }
}
