//! Position evaluation.

pub mod evaluation;
pub mod evaluation_tables;
pub mod terms;
mod weights;

pub use evaluation::{board_material_score, is_endgame, score};
