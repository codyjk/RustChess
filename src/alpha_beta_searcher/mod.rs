//! Generic alpha-beta search algorithm.

mod killer_moves;
mod mate_score;
pub mod search;
mod traits;
mod transposition_table;

#[cfg(test)]
mod tests;

pub use mate_score::MATE_SCORE;
pub use search::{SearchContext, SearchError, alpha_beta_search};
pub use traits::*;
pub use transposition_table::{BoundType, DEFAULT_TT_SIZE_MB, TranspositionTable};
