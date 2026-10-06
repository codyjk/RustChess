//! Pawn promotion moves: apply and undo.

use core::fmt;

use common::bitboard::Square;
#[cfg(feature = "instrumentation")]
use tracing::instrument;

use super::capture::Capture;
use super::chess_move_effect::ChessMoveEffect;
use super::standard::StandardChessMove;
use super::traits::ChessMoveType;
use crate::board::Board;
use crate::board::error::BoardError;
use crate::board::piece::Piece;

/// Represents a pawn promotion chess move. The board logic is implemented as
/// a superset of a standard pawn move, but at the end, the pawn is replaced
/// with the promotion piece.
#[derive(Clone, Eq)]
pub struct PawnPromotionChessMove {
    from_square: Square,
    to_square: Square,
    captures: Option<Capture>,
    promote_to_piece: Piece,
    effect: Option<ChessMoveEffect>,
}

/// `PartialEq`, `Ord`, and `PartialOrd` ignore the `effect` field (see `StandardChessMove`).
impl PartialEq for PawnPromotionChessMove {
    fn eq(&self, other: &Self) -> bool {
        self.from_square == other.from_square
            && self.to_square == other.to_square
            && self.captures == other.captures
            && self.promote_to_piece == other.promote_to_piece
    }
}

impl Ord for PawnPromotionChessMove {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.from_square
            .cmp(&other.from_square)
            .then(self.to_square.cmp(&other.to_square))
            .then(self.captures.cmp(&other.captures))
            .then(self.promote_to_piece.cmp(&other.promote_to_piece))
    }
}

impl PartialOrd for PawnPromotionChessMove {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PawnPromotionChessMove {
    pub fn new(
        from_square: Square,
        to_square: Square,
        captures: Option<Capture>,
        promote_to_piece: Piece,
    ) -> Self {
        Self {
            from_square,
            to_square,
            captures,
            promote_to_piece,
            effect: None,
        }
    }

    pub fn to_square(&self) -> Square {
        self.to_square
    }

    pub fn from_square(&self) -> Square {
        self.from_square
    }

    pub fn captures(&self) -> Option<Capture> {
        self.captures
    }

    pub fn effect(&self) -> Option<ChessMoveEffect> {
        self.effect
    }

    pub fn set_effect(&mut self, effect: ChessMoveEffect) {
        self.effect = Some(effect);
    }

    pub fn promote_to_piece(&self) -> Piece {
        self.promote_to_piece
    }

    /// Moves the pawn and replaces it with the promotion piece.
    ///
    /// # Errors
    ///
    /// Returns the errors of `StandardChessMove::apply`. Returns
    /// `BoardError::PromotionNonPawnError` if the moved piece is not a pawn.
    #[must_use = "move application may fail"]
    #[cfg_attr(feature = "instrumentation", instrument(skip_all))]
    pub fn apply(&self, board: &mut Board) -> Result<(), BoardError> {
        let PawnPromotionChessMove {
            from_square,
            to_square,
            captures: expected_captures,
            promote_to_piece,
            ..
        } = self;

        // This is a special case. It's like a standard move, but we replace the
        // pawn at the end. So apply the standard move first.
        let standard_move = StandardChessMove::new(*from_square, *to_square, *expected_captures);
        standard_move.apply(board)?;

        // Then, we perform the promotion.
        match board.remove(*to_square) {
            Some((Piece::Pawn, color)) => {
                board.put(*to_square, *promote_to_piece, color)?;
            }
            _ => return Err(BoardError::PromotionNonPawnError),
        }

        Ok(())
    }

    /// Replaces the promotion piece with a pawn and moves the pawn back.
    ///
    /// # Errors
    ///
    /// Returns `BoardError::PromotionNonPawnError` if the target square does not hold the promotion
    /// piece. Returns the errors of `StandardChessMove::undo`.
    ///
    /// # Panics
    ///
    /// Panics if the start square is not empty.
    #[must_use = "move undo may fail"]
    #[cfg_attr(feature = "instrumentation", instrument(skip_all))]
    pub fn undo(&self, board: &mut Board) -> Result<(), BoardError> {
        let PawnPromotionChessMove {
            from_square,
            to_square,
            captures: expected_captures,
            promote_to_piece,
            ..
        } = self;

        // Undo the promotion first.
        match board.remove(*to_square) {
            Some((piece, color)) if piece == *promote_to_piece => {
                board.put(*to_square, Piece::Pawn, color)?;
            }
            _ => return Err(BoardError::PromotionNonPawnError),
        }

        // Then, undo the standard move.
        let standard_move = StandardChessMove::new(*from_square, *to_square, *expected_captures);
        standard_move.undo(board)?;

        Ok(())
    }
}

impl ChessMoveType for PawnPromotionChessMove {
    fn from_square(&self) -> Square {
        self.from_square
    }

    fn to_square(&self) -> Square {
        self.to_square
    }

    fn effect(&self) -> Option<ChessMoveEffect> {
        self.effect
    }

    fn set_effect(&mut self, effect: ChessMoveEffect) {
        self.effect = Some(effect);
    }

    fn apply(&self, board: &mut Board) -> Result<(), BoardError> {
        PawnPromotionChessMove::apply(self, board)
    }

    fn undo(&self, board: &mut Board) -> Result<(), BoardError> {
        PawnPromotionChessMove::undo(self, board)
    }
}

impl fmt::Display for PawnPromotionChessMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let captures_msg = match self.captures {
            Some(capture) => format!(" (captures {})", capture.0),
            None => "".to_string(),
        };
        let check_or_checkmate_msg = match self.effect() {
            Some(ChessMoveEffect::Check) => "check",
            Some(ChessMoveEffect::Checkmate) => "checkmate",
            _ => "",
        };

        write!(
            f,
            "promote {}{}{}{}",
            self.from_square.to_algebraic(),
            self.to_square.to_algebraic(),
            captures_msg,
            check_or_checkmate_msg,
        )
    }
}

impl fmt::Debug for PawnPromotionChessMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        format!("{self}").fmt(f)
    }
}

#[macro_export]
macro_rules! promotion {
    ($from:expr, $to:expr, $captures:expr, $piece:expr) => {{
        let mut chess_move =
            ChessMove::PawnPromotion(PawnPromotionChessMove::new($from, $to, $captures, $piece));
        chess_move.set_effect($crate::chess_move::chess_move_effect::ChessMoveEffect::None);
        chess_move
    }};
}

#[cfg(test)]
mod tests {
    use common::bitboard::*;

    use super::*;
    use crate::board::color::Color;
    use crate::chess_position;

    #[test]
    fn test_apply_and_undo_pawn_promotion() {
        let mut board = chess_position! {
            ........
            P.......
            ........
            ........
            ........
            ........
            ........
            ........
        };

        let promotion = PawnPromotionChessMove::new(A7, A8, None, Piece::Queen);

        promotion.apply(&mut board).unwrap();
        assert_eq!(None, board.get(A7));
        assert_eq!(Some((Piece::Queen, Color::White)), board.get(A8));

        promotion.undo(&mut board).unwrap();
        assert_eq!(Some((Piece::Pawn, Color::White)), board.get(A7));
        assert_eq!(None, board.get(A8));
    }

    #[test]
    fn test_apply_and_undo_pawn_promotion_with_capture() {
        let mut board = chess_position! {
            .r......
            P.......
            ........
            ........
            ........
            ........
            ........
            ........
        };

        let promotion =
            PawnPromotionChessMove::new(A7, B8, Some(Capture(Piece::Rook)), Piece::Queen);

        promotion.apply(&mut board).unwrap();
        assert_eq!(None, board.get(A7));
        assert_eq!(Some((Piece::Queen, Color::White)), board.get(B8));

        promotion.undo(&mut board).unwrap();
        assert_eq!(Some((Piece::Pawn, Color::White)), board.get(A7));
        assert_eq!(Some((Piece::Rook, Color::Black)), board.get(B8));
    }

    #[test]
    fn test_zobrist_hashing_reversible_for_pawn_promotion() {
        let mut board = chess_position! {
            ........
            P.......
            ........
            ........
            ........
            ........
            ........
            ........
        };
        let initial_hash = board.current_position_hash();

        let promotion = PawnPromotionChessMove::new(A7, A8, None, Piece::Queen);
        promotion.apply(&mut board).unwrap();
        assert_ne!(initial_hash, board.current_position_hash());

        promotion.undo(&mut board).unwrap();
        assert_eq!(initial_hash, board.current_position_hash());
    }
}
