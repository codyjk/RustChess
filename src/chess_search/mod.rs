//! Chess-specific implementation of the alpha-beta search traits.

pub mod history_table;
pub mod implementation;
mod move_orderer;
pub mod see;

#[cfg(test)]
mod tests;

pub use history_table::HistoryTable;
pub use implementation::{
    ChessEvaluator, ChessMoveGenerator, clear_move_history, search_best_move,
    search_best_move_with_contempt,
};
pub use move_orderer::ChessMoveOrderer;
