//! Chess move generation algorithms.

pub mod generator;
mod magic_table;
pub mod rules;
pub mod targets;

pub use generator::{ChessMoveList, MoveGenerator, PAWN_PROMOTIONS};
pub use rules::{
    current_player_is_in_check, game_ending, player_is_in_check, player_is_in_checkmate, GameEnding,
};
pub use targets::{PieceTarget, PieceTargetList, Targets};
