//! A game as plain data: the start position and the moves in UCI notation.
//!
//! A record is enough to rebuild a game. The engine can replay it to take back moves, and a user
//! interface can keep it, send it, or save it.

use common::bitboard::Square;

use crate::board::piece::Piece;

/// The start position and the moves of a game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameRecord {
    /// The start position, in FEN notation.
    pub start_fen: String,
    /// The moves from the start position, in UCI notation, for example `e2e4` or `e7e8q`.
    pub moves: Vec<String>,
}

/// A move in UCI notation, split into its parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UciMove {
    pub from: Square,
    pub to: Square,
    /// The new piece of a pawn promotion.
    pub promotion: Option<Piece>,
}

/// Parses a move in UCI notation: 2 squares and, for a promotion, `q`, `r`, `b`, or `n`. Returns
/// `None` if the text is not in this form.
pub fn parse_uci_move(text: &str) -> Option<UciMove> {
    if !text.is_ascii() || !(4..=5).contains(&text.len()) {
        return None;
    }
    let from = Square::from_algebraic(&text[0..2])?;
    let to = Square::from_algebraic(&text[2..4])?;
    let promotion = match text[4..].chars().next() {
        None => None,
        Some('q') => Some(Piece::Queen),
        Some('r') => Some(Piece::Rook),
        Some('b') => Some(Piece::Bishop),
        Some('n') => Some(Piece::Knight),
        Some(_) => return None,
    };
    Some(UciMove {
        from,
        to,
        promotion,
    })
}

#[cfg(test)]
mod tests {
    use common::bitboard::{E2, E4, E7, E8};

    use super::*;

    #[test]
    fn test_parse_uci_move() {
        assert_eq!(
            parse_uci_move("e2e4"),
            Some(UciMove {
                from: E2,
                to: E4,
                promotion: None
            })
        );
        assert_eq!(
            parse_uci_move("e7e8n"),
            Some(UciMove {
                from: E7,
                to: E8,
                promotion: Some(Piece::Knight)
            })
        );
    }

    #[test]
    fn test_parse_uci_move_rejects_bad_text() {
        for text in [
            "", "e2", "e2e", "e2e4qq", "e9e4", "e2i4", "e7e8k", "e7e8Q", "é2e4", "e2é4",
        ] {
            assert_eq!(parse_uci_move(text), None, "{text:?}");
        }
    }
}
