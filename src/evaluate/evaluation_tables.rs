//! Evaluation constants that are not weights: the game phase, file masks, and the material
//! values for move ordering. The weights are in `weights.rs`.

use common::bitboard::bitboard::Bitboard;

/// Material values for move ordering (MVV-LVA). The evaluation uses `weights.rs`.
/// Matches ordering of `Piece` enum: [pawn, knight, bishop, rook, queen, king].
pub const MATERIAL_VALUES: [i16; 6] = [100, 320, 330, 500, 900, 20000];

/// Returns the piece-square table index of a piece on the square `square_index` (a1 = 0).
///
/// The tables list rank 8 first, from White's point of view. For White the rank is flipped. For
/// Black, whose point of view is the reverse, the square index is the table index. Thus a black
/// piece gets the same bonus as a white piece on the mirrored square.
#[inline(always)]
pub const fn pst_index(is_white: bool, square_index: usize) -> usize {
    if is_white {
        square_index ^ 56
    } else {
        square_index
    }
}

// --- Game phase weights ---

/// Phase contribution per piece type: Knight=1, Bishop=1, Rook=2, Queen=4.
/// Index matches `Piece` enum: [pawn, knight, bishop, rook, queen, king].
pub const PHASE_WEIGHTS: [u8; 6] = [0, 1, 1, 2, 4, 0];

/// Maximum game phase value (all minor pieces + rooks + queens for both sides).
/// 2*(2*1 + 2*1 + 2*2 + 1*4) = 2*12 = 24
pub const MAX_PHASE: u8 = 24;

// --- File and rank masks for positional evaluation ---

pub const FILE_MASKS: [Bitboard; 8] = [
    Bitboard::A_FILE,
    Bitboard::B_FILE,
    Bitboard::C_FILE,
    Bitboard::D_FILE,
    Bitboard::E_FILE,
    Bitboard::F_FILE,
    Bitboard::G_FILE,
    Bitboard::H_FILE,
];

/// Adjacent file masks for each file (files to the left and right).
pub const ADJACENT_FILES: [Bitboard; 8] = [
    // A: only B
    Bitboard::B_FILE,
    // B: A | C
    Bitboard(Bitboard::A_FILE.0 | Bitboard::C_FILE.0),
    // C: B | D
    Bitboard(Bitboard::B_FILE.0 | Bitboard::D_FILE.0),
    // D: C | E
    Bitboard(Bitboard::C_FILE.0 | Bitboard::E_FILE.0),
    // E: D | F
    Bitboard(Bitboard::D_FILE.0 | Bitboard::F_FILE.0),
    // F: E | G
    Bitboard(Bitboard::E_FILE.0 | Bitboard::G_FILE.0),
    // G: F | H
    Bitboard(Bitboard::F_FILE.0 | Bitboard::H_FILE.0),
    // H: only G
    Bitboard::G_FILE,
];
