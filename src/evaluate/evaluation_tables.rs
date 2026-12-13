//! Evaluation constants: material values, piece-square tables, and positional
//! scoring tables used by the evaluation function.

use common::bitboard::bitboard::Bitboard;

/// Matches ordering of `Piece` enum.
/// [pawn, knight, bishop, rook, queen, king]
pub const MATERIAL_VALUES: [i16; 6] = [100, 320, 330, 500, 900, 20000];

/// Midgame piece-square tables.
/// [pawn, knight, bishop, rook, queen, king]
#[rustfmt::skip]
pub const BONUS_TABLES_MG: [[i16; 64]; 6] = [
    PAWN_BONUSES_MG,
    KNIGHT_BONUSES_MG,
    BISHOP_BONUSES_MG,
    ROOK_BONUSES_MG,
    QUEEN_BONUSES_MG,
    KING_MIDGAME_BONUSES,
];

/// Endgame piece-square tables.
/// [pawn, knight, bishop, rook, queen, king]
#[rustfmt::skip]
pub const BONUS_TABLES_EG: [[i16; 64]; 6] = [
    PAWN_BONUSES_EG,
    KNIGHT_BONUSES_EG,
    BISHOP_BONUSES_EG,
    ROOK_BONUSES_EG,
    QUEEN_BONUSES_EG,
    KING_ENDGAME_BONUSES,
];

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

// --- Pawn PST (midgame and endgame) ---

#[rustfmt::skip]
pub const PAWN_BONUSES_MG: [i16; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
    50, 50, 50, 50, 50, 50, 50, 50,
    10, 10, 20, 30, 30, 20, 10, 10,
     5,  5, 10, 25, 25, 10,  5,  5,
     0,  0,  0, 20, 20,  0,  0,  0,
     5, -5,-10,  0,  0,-10, -5,  5,
     5, 10, 10,-20,-20, 10, 10,  5,
     0,  0,  0,  0,  0,  0,  0,  0
];

/// Endgame pawn table: advanced pawns are more valuable (closer to promotion).
#[rustfmt::skip]
pub const PAWN_BONUSES_EG: [i16; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
    70, 70, 70, 70, 70, 70, 70, 70,
    40, 40, 40, 40, 40, 40, 40, 40,
    20, 20, 20, 20, 20, 20, 20, 20,
    10, 10, 10, 10, 10, 10, 10, 10,
     5,  5,  5,  5,  5,  5,  5,  5,
     0,  0,  0,  0,  0,  0,  0,  0,
     0,  0,  0,  0,  0,  0,  0,  0
];

// --- Knight PST (midgame and endgame) ---

#[rustfmt::skip]
pub const KNIGHT_BONUSES_MG: [i16; 64] = [
    -50,-40,-30,-30,-30,-30,-40,-50,
    -40,-20,  0,  0,  0,  0,-20,-40,
    -30,  0, 10, 15, 15, 10,  0,-30,
    -30,  5, 15, 20, 20, 15,  5,-30,
    -30,  0, 15, 20, 20, 15,  0,-30,
    -30,  5, 10, 15, 15, 10,  5,-30,
    -40,-20,  0,  5,  5,  0,-20,-40,
    -50,-40,-30,-30,-30,-30,-40,-50,
];

/// Endgame knight: centralization is even more important (fewer pieces = less mobility on rim).
#[rustfmt::skip]
pub const KNIGHT_BONUSES_EG: [i16; 64] = [
    -50,-40,-30,-30,-30,-30,-40,-50,
    -40,-20,  0,  5,  5,  0,-20,-40,
    -30,  0, 15, 20, 20, 15,  0,-30,
    -30,  5, 20, 25, 25, 20,  5,-30,
    -30,  5, 20, 25, 25, 20,  5,-30,
    -30,  0, 15, 20, 20, 15,  0,-30,
    -40,-20,  0,  5,  5,  0,-20,-40,
    -50,-40,-30,-30,-30,-30,-40,-50,
];

// --- Bishop PST (midgame and endgame) ---

#[rustfmt::skip]
pub const BISHOP_BONUSES_MG: [i16; 64] = [
    -20,-10,-10,-10,-10,-10,-10,-20,
    -10,  0,  0,  0,  0,  0,  0,-10,
    -10,  0,  5, 10, 10,  5,  0,-10,
    -10,  5,  5, 10, 10,  5,  5,-10,
    -10,  0, 10, 10, 10, 10,  0,-10,
    -10, 10, 10, 10, 10, 10, 10,-10,
    -10,  5,  0,  0,  0,  0,  5,-10,
    -20,-10,-10,-10,-10,-10,-10,-20,
];

/// Endgame bishop: long diagonals and central squares become more valuable.
#[rustfmt::skip]
pub const BISHOP_BONUSES_EG: [i16; 64] = [
    -20,-10,-10,-10,-10,-10,-10,-20,
    -10,  0,  0,  5,  5,  0,  0,-10,
    -10,  0, 10, 15, 15, 10,  0,-10,
    -10,  5, 15, 15, 15, 15,  5,-10,
    -10,  5, 15, 15, 15, 15,  5,-10,
    -10,  0, 10, 15, 15, 10,  0,-10,
    -10,  0,  0,  5,  5,  0,  0,-10,
    -20,-10,-10,-10,-10,-10,-10,-20,
];

// --- Rook PST (midgame and endgame) ---

#[rustfmt::skip]
pub const ROOK_BONUSES_MG: [i16; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
     5, 10, 10, 10, 10, 10, 10,  5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
    -5,  0,  0,  0,  0,  0,  0, -5,
     0,  0,  0,  5,  5,  0,  0,  0
];

/// Endgame rook: 7th rank and central files become more valuable.
#[rustfmt::skip]
pub const ROOK_BONUSES_EG: [i16; 64] = [
     0,  0,  0,  0,  0,  0,  0,  0,
    10, 15, 15, 15, 15, 15, 15, 10,
     0,  0,  0,  5,  5,  0,  0,  0,
     0,  0,  0,  5,  5,  0,  0,  0,
     0,  0,  0,  5,  5,  0,  0,  0,
     0,  0,  0,  5,  5,  0,  0,  0,
     0,  0,  0,  0,  0,  0,  0,  0,
     0,  0,  0,  5,  5,  0,  0,  0
];

// --- Queen PST (midgame and endgame) ---

#[rustfmt::skip]
pub const QUEEN_BONUSES_MG: [i16; 64] = [
    -20,-10,-10, -5, -5,-10,-10,-20,
    -10,  0,  0,  0,  0,  0,  0,-10,
    -10,  0,  5,  5,  5,  5,  0,-10,
     -5,  0,  5,  5,  5,  5,  0, -5,
      0,  0,  5,  5,  5,  5,  0, -5,
    -10,  5,  5,  5,  5,  5,  0,-10,
    -10,  0,  5,  0,  0,  0,  0,-10,
    -20,-10,-10, -5, -5,-10,-10,-20
];

/// Endgame queen: more centralized, slightly less edge penalty.
#[rustfmt::skip]
pub const QUEEN_BONUSES_EG: [i16; 64] = [
    -20,-10,-10, -5, -5,-10,-10,-20,
    -10,  0,  5,  5,  5,  5,  0,-10,
    -10,  5, 10, 10, 10, 10,  5,-10,
     -5,  5, 10, 10, 10, 10,  5, -5,
     -5,  5, 10, 10, 10, 10,  5, -5,
    -10,  5, 10, 10, 10, 10,  5,-10,
    -10,  0,  5,  5,  5,  5,  0,-10,
    -20,-10,-10, -5, -5,-10,-10,-20
];

#[rustfmt::skip]
pub const KING_MIDGAME_BONUSES: [i16; 64] = [
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -30,-40,-40,-50,-50,-40,-40,-30,
    -20,-30,-30,-40,-40,-30,-30,-20,
    -10,-20,-20,-20,-20,-20,-20,-10,
     20, 20,  0,  0,  0,  0, 20, 20,
     20, 30, 10,  0,  0, 10, 30, 20
];

#[rustfmt::skip]
pub const KING_ENDGAME_BONUSES: [i16; 64] = [
    -50,-40,-30,-20,-20,-30,-40,-50,
    -30,-20,-10,  0,  0,-10,-20,-30,
    -30,-10, 20, 30, 30, 20,-10,-30,
    -30,-10, 30, 40, 40, 30,-10,-30,
    -30,-10, 30, 40, 40, 30,-10,-30,
    -30,-10, 20, 30, 30, 20,-10,-30,
    -30,-30,  0,  0,  0,  0,-30,-30,
    -50,-30,-30,-30,-30,-30,-30,-50
];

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

/// Passed pawn bonus by rank (from White's perspective, index 0 = rank 1).
/// Rank 1 and rank 8 are 0 (pawns can't be on rank 1, rank 8 = promotion).
pub const PASSED_PAWN_BONUS_MG: [i16; 8] = [0, 5, 10, 20, 35, 50, 80, 0];
pub const PASSED_PAWN_BONUS_EG: [i16; 8] = [0, 10, 15, 30, 50, 70, 100, 0];

/// Penalty per extra pawn on the same file (doubled pawns).
pub const DOUBLED_PAWN_PENALTY: i16 = 10;

/// Penalty per isolated pawn (no friendly pawns on adjacent files).
pub const ISOLATED_PAWN_PENALTY: i16 = 12;

/// Bishop pair bonus.
pub const BISHOP_PAIR_BONUS_MG: i16 = 30;
pub const BISHOP_PAIR_BONUS_EG: i16 = 50;

/// Rook on open file bonus (no pawns on file) -- midgame/endgame.
pub const ROOK_OPEN_FILE_BONUS_MG: i16 = 20;
pub const ROOK_OPEN_FILE_BONUS_EG: i16 = 10;

/// Rook on semi-open file bonus (no friendly pawns on file) -- midgame/endgame.
pub const ROOK_SEMI_OPEN_FILE_BONUS_MG: i16 = 10;
pub const ROOK_SEMI_OPEN_FILE_BONUS_EG: i16 = 5;

/// Rook on 7th rank bonus -- midgame/endgame.
pub const ROOK_ON_SEVENTH_BONUS_MG: i16 = 15;
pub const ROOK_ON_SEVENTH_BONUS_EG: i16 = 30;

/// King safety: pawn shield bonus per shielding pawn (midgame only).
pub const PAWN_SHIELD_BONUS: i16 = 8;

/// King safety: penalty per open file near king (midgame only).
pub const KING_OPEN_FILE_PENALTY: i16 = 15;

/// King safety: penalty per attack unit on king zone (midgame only).
pub const KING_ATTACK_UNIT_PENALTY: i16 = 4;

// --- Knight outpost bonuses ---

/// Knight on outpost square (no enemy pawns on adjacent files ahead).
pub const KNIGHT_OUTPOST_BONUS_MG: i16 = 15;
pub const KNIGHT_OUTPOST_BONUS_EG: i16 = 10;

/// Extra bonus when outpost knight is supported by a friendly pawn.
pub const KNIGHT_OUTPOST_SUPPORTED_MG: i16 = 10;
pub const KNIGHT_OUTPOST_SUPPORTED_EG: i16 = 5;

// --- Additional pawn structure bonuses ---

/// Backward pawn penalty (can't advance, stop square attacked by enemy pawn).
pub const BACKWARD_PAWN_PENALTY_MG: i16 = 8;
pub const BACKWARD_PAWN_PENALTY_EG: i16 = 10;

/// Connected pawn bonus (friendly pawn on adjacent file supporting).
pub const CONNECTED_PAWN_BONUS_MG: i16 = 4;
pub const CONNECTED_PAWN_BONUS_EG: i16 = 6;

// --- Piece mobility bonuses (per available square) ---
// Only knight and bishop mobility are computed; rook/queen mobility is too
// expensive per-node relative to the marginal benefit (PSTs already capture it).

pub const KNIGHT_MOBILITY_MG: i16 = 4;
pub const KNIGHT_MOBILITY_EG: i16 = 4;
pub const BISHOP_MOBILITY_MG: i16 = 3;
pub const BISHOP_MOBILITY_EG: i16 = 3;
