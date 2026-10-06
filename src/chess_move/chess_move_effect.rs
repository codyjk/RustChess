//! The `ChessMoveEffect` type: check, checkmate, or no effect.

#[derive(Debug, PartialEq, Clone, Copy, Eq, PartialOrd, Ord)]
pub enum ChessMoveEffect {
    None,
    Check,
    Checkmate,
}
