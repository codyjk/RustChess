//! Chess move generation algorithms.

pub mod generator;
mod magic_table;
#[cfg(test)]
mod perft_tests;
pub mod rules;
pub mod targets;

#[cfg(test)]
pub(crate) use generator::random_positions;
pub use generator::{ChessMoveList, MoveGenerator, PAWN_PROMOTIONS};
pub use rules::{
    GameEnding, current_player_is_in_check, game_ending, player_is_in_check, player_is_in_checkmate,
};
pub use targets::{PieceTarget, PieceTargetList, Targets};
