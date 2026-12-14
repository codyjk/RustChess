//! The `PositionInfo` type: the Zobrist hash of the position, updated after each change.

use common::bitboard::Square;

use super::color::Color;
use super::piece::Piece;

// The build script writes `pub` items. Only this file uses them.
#[expect(unreachable_pub)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/zobrist_table.rs"));
}
use generated::*;

/// Stores information about state changes related to the current (and previous) positions.
/// Holds the logic for incrementally updating the hash of the current position using
/// Zobrist hashing: <https://www.chessprogramming.org/Zobrist_Hashing>
#[derive(Clone, Default)]
pub(super) struct PositionInfo {
    current_position_hash: u64,
    /// The hash of the position before each move that is applied now, oldest first. A null move
    /// adds `NULL_MOVE_MARKER`.
    history: Vec<u64>,
}

/// The history entry for a null move. A repetition across a null move is not a real repetition,
/// so the scan stops here. A real position hash of 0 is very unlikely, and would only end a scan
/// early.
const NULL_MOVE_MARKER: u64 = 0;

impl PositionInfo {
    pub(super) fn new() -> Self {
        Default::default()
    }

    pub(super) fn update_zobrist_hash_toggle_piece(
        &mut self,
        square: Square,
        piece: Piece,
        color: Color,
    ) {
        let piece_hash =
            ZOBRIST_PIECES_TABLE[piece as usize][square.index() as usize][color as usize];
        self.current_position_hash ^= piece_hash;
    }

    pub(super) fn update_zobrist_hash_toggle_en_passant_target(&mut self, square: Option<Square>) {
        let Some(sq) = square else { return };
        self.current_position_hash ^= ZOBRIST_EN_PASSANT_TABLE[sq.index() as usize];
    }

    pub(super) fn update_zobrist_hash_toggle_castling_rights(&mut self, castling_rights: u8) {
        self.current_position_hash ^= ZOBRIST_CASTLING_RIGHTS_TABLE[castling_rights as usize];
    }

    pub(super) fn update_zobrist_hash_toggle_turn(&mut self) {
        self.current_position_hash ^= ZOBRIST_TURN;
    }

    pub(super) fn current_position_hash(&self) -> u64 {
        self.current_position_hash
    }

    pub(super) fn push_history(&mut self) {
        self.history.push(self.current_position_hash);
    }

    pub(super) fn push_null_move_marker(&mut self) {
        self.history.push(NULL_MOVE_MARKER);
    }

    pub(super) fn pop_history(&mut self) {
        self.history.pop();
    }

    /// Whether the current position occurred before, with the same side to move, in the last
    /// `reversible_plies` plies. Moves before that were captures or pawn moves, so no earlier
    /// position can be the same.
    pub(super) fn is_repetition(&self, reversible_plies: usize) -> bool {
        let limit = reversible_plies.min(self.history.len());
        // The position `plies` plies ago is at `len - plies`. Look at each entry for a null move
        // marker, but compare only at an even number of plies: only those have the same side to
        // move.
        for plies in 1..=limit {
            match self.history[self.history.len() - plies] {
                NULL_MOVE_MARKER => return false,
                hash if plies % 2 == 0 && hash == self.current_position_hash => return true,
                _ => {}
            }
        }
        false
    }
}

#[cfg(test)]
// The loop index is also the square number, so a range loop is the clearest form.
#[allow(clippy::needless_range_loop)]
mod tests {
    use common::bitboard::{ORDERED_SQUARES, Square};

    use super::*;

    #[test]
    fn test_zobrist_hashing_piece_placement() {
        let mut position_info = PositionInfo::new();
        let mut hash = 0;
        for i in 0..64 {
            let random_piece = Piece::from_usize(i % 6);
            position_info.update_zobrist_hash_toggle_piece(
                Square::new(i as u8),
                random_piece,
                Color::White,
            );
            hash ^= ZOBRIST_PIECES_TABLE[random_piece as usize][i][Color::White as usize];
        }
        assert_eq!(position_info.current_position_hash(), hash);
    }

    #[test]
    fn test_zobrist_hashing_en_passant_target() {
        let mut position_info = PositionInfo::new();
        let mut hash = 0;
        let pairs = ZOBRIST_EN_PASSANT_TABLE.iter().zip(ORDERED_SQUARES.iter());
        for (zobrist_num, square) in pairs {
            position_info.update_zobrist_hash_toggle_en_passant_target(Some(*square));
            hash ^= zobrist_num;
        }
        assert_eq!(position_info.current_position_hash(), hash);
    }

    #[test]
    fn test_zobrist_hashing_castling_rights() {
        let mut position_info = PositionInfo::new();
        let mut hash = 0;
        for (i, zobrist_num) in ZOBRIST_CASTLING_RIGHTS_TABLE.iter().enumerate() {
            position_info.update_zobrist_hash_toggle_castling_rights(i as u8);
            hash ^= zobrist_num;
        }
        assert_eq!(position_info.current_position_hash(), hash);
    }

    #[test]
    fn test_zobrist_turn_toggle_changes_hash() {
        let mut position_info = PositionInfo::new();
        let original_hash = position_info.current_position_hash();

        position_info.update_zobrist_hash_toggle_turn();
        let toggled_hash = position_info.current_position_hash();
        assert_ne!(
            original_hash, toggled_hash,
            "Toggling turn should change the hash"
        );

        position_info.update_zobrist_hash_toggle_turn();
        let restored_hash = position_info.current_position_hash();
        assert_eq!(
            original_hash, restored_hash,
            "Toggling turn twice should restore the hash"
        );
    }

    #[test]
    fn test_zobrist_piece_hashing_reversible() {
        let mut position_info = PositionInfo::new();
        let mut hash = 0;
        for i in 0..64 {
            let random_piece = Piece::from_usize(i % 6);
            position_info.update_zobrist_hash_toggle_piece(
                Square::new(i as u8),
                random_piece,
                Color::White,
            );
            hash ^= ZOBRIST_PIECES_TABLE[random_piece as usize][i][Color::White as usize];
        }
        assert_eq!(position_info.current_position_hash(), hash);
        for i in 0..64 {
            let random_piece = Piece::from_usize(i % 6);
            position_info.update_zobrist_hash_toggle_piece(
                Square::new(i as u8),
                random_piece,
                Color::White,
            );
            hash ^= ZOBRIST_PIECES_TABLE[random_piece as usize][i][Color::White as usize];
        }
        assert_eq!(hash, 0);
        assert_eq!(position_info.current_position_hash(), hash);
    }
}
