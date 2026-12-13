//! Castle moves: apply and undo.

use core::fmt;

use common::bitboard::{Bitboard, Square, *};
#[cfg(feature = "instrumentation")]
use tracing::instrument;

use super::chess_move_effect::ChessMoveEffect;
use super::traits::ChessMoveType;
use crate::board::Board;
use crate::board::castle_rights::CastleRights;
use crate::board::color::Color;
use crate::board::error::BoardError;
use crate::board::piece::Piece;

/// Represents a castle move in chess.
#[derive(Clone, Eq)]
pub struct CastleChessMove {
    /// The square the king is moving from
    from_square: Square,

    /// The square the king is moving to
    to_square: Square,

    effect: Option<ChessMoveEffect>,
}

/// `PartialEq`, `Ord`, and `PartialOrd` ignore the `effect` field (see `StandardChessMove`).
impl PartialEq for CastleChessMove {
    fn eq(&self, other: &Self) -> bool {
        self.from_square == other.from_square && self.to_square == other.to_square
    }
}

impl Ord for CastleChessMove {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.from_square
            .cmp(&other.from_square)
            .then(self.to_square.cmp(&other.to_square))
    }
}

impl PartialOrd for CastleChessMove {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl CastleChessMove {
    fn new(from_square: Square, to_square: Square) -> Self {
        Self {
            from_square,
            to_square,
            effect: None,
        }
    }

    pub fn castle_kingside(color: Color) -> Self {
        match color {
            Color::White => Self::new(E1, G1),
            Color::Black => Self::new(E8, G8),
        }
    }

    pub fn castle_queenside(color: Color) -> Self {
        match color {
            Color::White => Self::new(E1, C1),
            Color::Black => Self::new(E8, C8),
        }
    }

    pub fn to_square(&self) -> Square {
        self.to_square
    }

    pub fn from_square(&self) -> Square {
        self.from_square
    }

    pub fn effect(&self) -> Option<ChessMoveEffect> {
        self.effect
    }

    pub fn set_effect(&mut self, effect: ChessMoveEffect) {
        self.effect = Some(effect);
    }

    /// Returns castle details: (color, `is_kingside`, `rook_from`, `rook_to`)
    fn castle_details(&self) -> Result<(Color, bool, Square, Square), BoardError> {
        let king_from = self.from_square;
        let king_to = self.to_square;

        let kingside = match king_to.index().checked_sub(king_from.index()) {
            Some(2) => true,
            _ => match king_from.index().checked_sub(king_to.index()) {
                Some(2) => false,
                _ => return Err(BoardError::InvalidCastleMoveError),
            },
        };

        let overlaps_first_rank = king_from.overlaps(Bitboard::RANK_1);
        let overlaps_eighth_rank = king_from.overlaps(Bitboard::RANK_8);
        let color = match (overlaps_first_rank, overlaps_eighth_rank) {
            (true, false) => Color::White,
            (false, true) => Color::Black,
            _ => return Err(BoardError::InvalidCastleMoveError),
        };

        let (rook_from, rook_to) = match (color, kingside) {
            (Color::White, true) => (H1, F1),
            (Color::White, false) => (A1, D1),
            (Color::Black, true) => (H8, F8),
            (Color::Black, false) => (A8, D8),
        };

        Ok((color, kingside, rook_from, rook_to))
    }

    /// Moves the king and the rook to their castled squares.
    ///
    /// # Errors
    ///
    /// Returns `BoardError::InvalidCastleMoveError` if the king does not move 2 squares on its back
    /// rank. Returns `BoardError::InvalidCastleStateError` if the king or the rook is not on its
    /// start square, or if a target square is not empty.
    ///
    /// # Panics
    ///
    /// Panics only if the board state is not consistent. That is a bug.
    #[must_use = "move application may fail"]
    #[cfg_attr(feature = "instrumentation", instrument(skip_all))]
    pub fn apply(&self, board: &mut Board) -> Result<(), BoardError> {
        let king_from = self.from_square;
        let king_to = self.to_square;
        let (color, _, rook_from, rook_to) = self.castle_details()?;

        if board.get(king_from) != Some((Piece::King, color)) {
            return Err(BoardError::InvalidCastleStateError {
                msg: "king_from is not a king",
            });
        }

        if board.get(king_to).is_some() {
            return Err(BoardError::InvalidCastleStateError {
                msg: "king_to is not empty",
            });
        }

        if board.get(rook_from) != Some((Piece::Rook, color)) {
            return Err(BoardError::InvalidCastleStateError {
                msg: "rook_from is not a rook",
            });
        }

        if board.get(rook_to).is_some() {
            return Err(BoardError::InvalidCastleStateError {
                msg: "rook_to is not empty",
            });
        }

        board
            .remove(king_from)
            .expect("king should be on from_square");
        board
            .put(king_to, Piece::King, color)
            .expect("king_to should be empty");
        board
            .remove(rook_from)
            .expect("rook should be on rook_from");
        board
            .put(rook_to, Piece::Rook, color)
            .expect("rook_to should be empty");

        let lost_castle_rights = match color {
            Color::White => CastleRights::white_kingside() | CastleRights::white_queenside(),
            Color::Black => CastleRights::black_kingside() | CastleRights::black_queenside(),
        };

        board.increment_halfmove_clock();
        board.increment_fullmove_clock(color);
        board.push_en_passant_target(None);
        board.lose_castle_rights(lost_castle_rights);

        Ok(())
    }

    /// Moves the king and the rook back to their start squares.
    ///
    /// # Errors
    ///
    /// Returns `BoardError::InvalidCastleMoveError` if the king does not move 2 squares on its back
    /// rank. Returns `BoardError::InvalidCastleStateError` if the king or the rook is not on its
    /// castled square, or if a start square is not empty.
    ///
    /// # Panics
    ///
    /// Panics only if the board state is not consistent. That is a bug.
    #[must_use = "move undo may fail"]
    #[cfg_attr(feature = "instrumentation", instrument(skip_all))]
    pub fn undo(&self, board: &mut Board) -> Result<(), BoardError> {
        let king_from = self.from_square;
        let king_to = self.to_square;
        let (color, _, rook_from, rook_to) = self.castle_details()?;

        if board.get(king_to) != Some((Piece::King, color)) {
            return Err(BoardError::InvalidCastleStateError {
                msg: "king_to is not a king",
            });
        }

        if board.get(king_from).is_some() {
            return Err(BoardError::InvalidCastleStateError {
                msg: "king_from is not empty",
            });
        }

        if board.get(rook_to) != Some((Piece::Rook, color)) {
            return Err(BoardError::InvalidCastleStateError {
                msg: "rook_to is not a rook",
            });
        }

        if board.get(rook_from).is_some() {
            return Err(BoardError::InvalidCastleStateError {
                msg: "rook_from is not empty",
            });
        }

        board
            .remove(king_to)
            .expect("king should be on king_to when undoing");
        board
            .put(king_from, Piece::King, color)
            .expect("king_from should be empty when undoing");
        board
            .remove(rook_to)
            .expect("rook should be on rook_to when undoing");
        board
            .put(rook_from, Piece::Rook, color)
            .expect("rook_from should be empty when undoing");

        // Revert the board state.
        board.decrement_fullmove_clock(color);
        board.pop_halfmove_clock();
        board.pop_en_passant_target();
        board.pop_castle_rights();

        Ok(())
    }
}

impl ChessMoveType for CastleChessMove {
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
        CastleChessMove::apply(self, board)
    }

    fn undo(&self, board: &mut Board) -> Result<(), BoardError> {
        CastleChessMove::undo(self, board)
    }
}

impl fmt::Display for CastleChessMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let check_or_checkmate_msg = match self.effect() {
            Some(ChessMoveEffect::Check) => " (check)",
            Some(ChessMoveEffect::Checkmate) => " (checkmate)",
            _ => "",
        };
        write!(
            f,
            "castle {} {}{}",
            self.from_square.to_algebraic(),
            self.to_square.to_algebraic(),
            check_or_checkmate_msg,
        )
    }
}

impl fmt::Debug for CastleChessMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        format!("{self}").fmt(f)
    }
}

#[macro_export]
macro_rules! castle_kingside {
    ($color:expr) => {{
        let mut chess_move = ChessMove::Castle(CastleChessMove::castle_kingside($color));
        chess_move.set_effect($crate::chess_move::chess_move_effect::ChessMoveEffect::None);
        chess_move
    }};
}

#[macro_export]
macro_rules! castle_queenside {
    ($color:expr) => {{
        let mut chess_move = ChessMove::Castle(CastleChessMove::castle_queenside($color));
        chess_move.set_effect($crate::chess_move::chess_move_effect::ChessMoveEffect::None);
        chess_move
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chess_move::chess_move::ChessMove;
    use crate::chess_position;

    #[test]
    fn test_apply_and_undo_castle_white_kingside() {
        let mut board = chess_position! {
            ........
            ........
            ........
            ........
            ........
            ........
            ........
            ....K..R
        };

        let castle = castle_kingside!(Color::White);

        castle.apply(&mut board).unwrap();
        assert_eq!(Some((Piece::King, Color::White)), board.get(G1));
        assert_eq!(Some((Piece::Rook, Color::White)), board.get(F1));

        castle.undo(&mut board).unwrap();
        assert_eq!(Some((Piece::King, Color::White)), board.get(E1));
        assert_eq!(Some((Piece::Rook, Color::White)), board.get(H1));
    }

    #[test]
    fn test_apply_and_undo_castle_black_kingside() {
        let mut board = chess_position! {
            ....k..r
            ........
            ........
            ........
            ........
            ........
            ........
            ........
        };

        let castle = castle_kingside!(Color::Black);

        castle.apply(&mut board).unwrap();
        assert_eq!(Some((Piece::King, Color::Black)), board.get(G8));
        assert_eq!(Some((Piece::Rook, Color::Black)), board.get(F8));

        castle.undo(&mut board).unwrap();
        assert_eq!(Some((Piece::King, Color::Black)), board.get(E8));
        assert_eq!(Some((Piece::Rook, Color::Black)), board.get(H8));
    }

    #[test]
    fn test_apply_and_undo_castle_white_queenside() {
        let mut board = chess_position! {
            ........
            ........
            ........
            ........
            ........
            ........
            ........
            R...K...
        };

        let castle = castle_queenside!(Color::White);

        castle.apply(&mut board).unwrap();
        assert_eq!(Some((Piece::King, Color::White)), board.get(C1));
        assert_eq!(Some((Piece::Rook, Color::White)), board.get(D1));

        castle.undo(&mut board).unwrap();
        assert_eq!(Some((Piece::King, Color::White)), board.get(E1));
        assert_eq!(Some((Piece::Rook, Color::White)), board.get(A1));
    }

    #[test]
    fn test_apply_and_undo_castle_black_queenside() {
        let mut board = chess_position! {
            r...k...
            ........
            ........
            ........
            ........
            ........
            ........
            ........
        };

        let castle = castle_queenside!(Color::Black);

        castle.apply(&mut board).unwrap();
        assert_eq!(Some((Piece::King, Color::Black)), board.get(C8));
        assert_eq!(Some((Piece::Rook, Color::Black)), board.get(D8));

        castle.undo(&mut board).unwrap();
        assert_eq!(Some((Piece::King, Color::Black)), board.get(E8));
        assert_eq!(Some((Piece::Rook, Color::Black)), board.get(A8));
    }

    #[test]
    fn test_zobrist_hashing_reversible_for_castle() {
        let mut board = chess_position! {
            r...k..r
            ........
            ........
            ........
            ........
            ........
            ........
            ........
        };
        let initial_hash = board.current_position_hash();

        let castle = castle_queenside!(Color::Black);

        castle.apply(&mut board).unwrap();
        assert_ne!(
            initial_hash,
            board.current_position_hash(),
            "hash should change after applying queenside castle"
        );

        castle.undo(&mut board).unwrap();
        assert_eq!(
            initial_hash,
            board.current_position_hash(),
            "hash should be equal after undoing queenside castle"
        );

        let castle = castle_kingside!(Color::Black);

        castle.apply(&mut board).unwrap();
        assert_ne!(
            initial_hash,
            board.current_position_hash(),
            "hash should change after applying kingside castle"
        );

        castle.undo(&mut board).unwrap();
        assert_eq!(
            initial_hash,
            board.current_position_hash(),
            "hash should be equal after undoing kingside castle"
        );
    }
}
