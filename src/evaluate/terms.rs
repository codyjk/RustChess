//! The layout of the evaluation weights: the index of each term in `WEIGHTS`.
//!
//! Each term has a middlegame and an endgame weight. The evaluation counts each term for White
//! (positive) and for Black (negative), multiplies the counts by the weights, and blends the
//! middlegame and endgame sums by the game phase. The Texel tuner (`chess dev texel`) uses the
//! same counts to fit the weights, and writes them to `weights.rs`.

use std::fmt::Write as _;

use super::weights::{EG, MG};

/// A middlegame and an endgame weight, in centipawns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight {
    pub mg: i16,
    pub eg: i16,
}

/// Makes a weight. The short name keeps the generated table readable.
#[must_use]
pub const fn w(mg: i16, eg: i16) -> Weight {
    Weight { mg, eg }
}

/// Material, by `Piece` index (pawn, knight, bishop, rook, queen, king). The king entry is 0:
/// both sides always have a king.
pub const MATERIAL: usize = 0;
/// Piece-square tables: `PST + piece * 64 + pst_index(..)`. Rank 8 comes first, from White's
/// point of view.
pub const PST: usize = MATERIAL + 6;
/// Passed pawn bonus by rank, from the pawn owner's point of view (index 0 is rank 1).
pub const PASSED_PAWN: usize = PST + 6 * 64;
/// For each extra pawn on a file.
pub const DOUBLED_PAWN: usize = PASSED_PAWN + 8;
/// For each file with pawns but no pawns of the same color on the adjacent files.
pub const ISOLATED_PAWN: usize = DOUBLED_PAWN + 1;
pub const BACKWARD_PAWN: usize = ISOLATED_PAWN + 1;
pub const CONNECTED_PAWN: usize = BACKWARD_PAWN + 1;
pub const BISHOP_PAIR: usize = CONNECTED_PAWN + 1;
pub const KNIGHT_OUTPOST: usize = BISHOP_PAIR + 1;
/// Added to `KNIGHT_OUTPOST` when a friendly pawn defends the outpost.
pub const KNIGHT_OUTPOST_SUPPORTED: usize = KNIGHT_OUTPOST + 1;
pub const ROOK_OPEN_FILE: usize = KNIGHT_OUTPOST_SUPPORTED + 1;
pub const ROOK_SEMI_OPEN_FILE: usize = ROOK_OPEN_FILE + 1;
pub const ROOK_ON_SEVENTH: usize = ROOK_SEMI_OPEN_FILE + 1;
/// For each friendly pawn in the 2 ranks in front of the king, on the king file and the
/// adjacent files.
pub const PAWN_SHIELD: usize = ROOK_ON_SEVENTH + 1;
/// For each file without pawns, on the king file and the adjacent files.
pub const KING_OPEN_FILE: usize = PAWN_SHIELD + 1;
/// For each attack unit on the king zone. An enemy knight that attacks the zone is 2 units.
pub const KING_ATTACK_UNIT: usize = KING_OPEN_FILE + 1;
/// For each square that a knight attacks and that has no friendly piece.
pub const KNIGHT_MOBILITY: usize = KING_ATTACK_UNIT + 1;
/// For each square that a bishop attacks and that has no friendly piece.
pub const BISHOP_MOBILITY: usize = KNIGHT_MOBILITY + 1;
/// The number of weights.
pub const PARAM_COUNT: usize = BISHOP_MOBILITY + 1;

/// The groups of weights, in order: name, first index, number of weights. The tuner writes one
/// commented block for each group.
pub const GROUPS: [(&str, usize, usize); 23] = [
    ("MATERIAL", MATERIAL, 6),
    ("PST pawn", PST, 64),
    ("PST knight", PST + 64, 64),
    ("PST bishop", PST + 2 * 64, 64),
    ("PST rook", PST + 3 * 64, 64),
    ("PST queen", PST + 4 * 64, 64),
    ("PST king", PST + 5 * 64, 64),
    ("PASSED_PAWN", PASSED_PAWN, 8),
    ("DOUBLED_PAWN", DOUBLED_PAWN, 1),
    ("ISOLATED_PAWN", ISOLATED_PAWN, 1),
    ("BACKWARD_PAWN", BACKWARD_PAWN, 1),
    ("CONNECTED_PAWN", CONNECTED_PAWN, 1),
    ("BISHOP_PAIR", BISHOP_PAIR, 1),
    ("KNIGHT_OUTPOST", KNIGHT_OUTPOST, 1),
    ("KNIGHT_OUTPOST_SUPPORTED", KNIGHT_OUTPOST_SUPPORTED, 1),
    ("ROOK_OPEN_FILE", ROOK_OPEN_FILE, 1),
    ("ROOK_SEMI_OPEN_FILE", ROOK_SEMI_OPEN_FILE, 1),
    ("ROOK_ON_SEVENTH", ROOK_ON_SEVENTH, 1),
    ("PAWN_SHIELD", PAWN_SHIELD, 1),
    ("KING_OPEN_FILE", KING_OPEN_FILE, 1),
    ("KING_ATTACK_UNIT", KING_ATTACK_UNIT, 1),
    ("KNIGHT_MOBILITY", KNIGHT_MOBILITY, 1),
    ("BISHOP_MOBILITY", BISHOP_MOBILITY, 1),
];

/// The weights as pairs, from the middlegame and endgame arrays in `weights.rs`.
pub const WEIGHTS: [Weight; PARAM_COUNT] = {
    let mut weights = [w(0, 0); PARAM_COUNT];
    let mut i = 0;
    while i < PARAM_COUNT {
        weights[i] = w(MG[i], EG[i]);
        i += 1;
    }
    weights
};

/// Appends a formatted line to `out`.
fn writeln_to(out: &mut String, args: std::fmt::Arguments<'_>) {
    // Writing to a `String` cannot fail.
    let _ = writeln!(out, "{args}");
}

/// Writes the source of `weights.rs` for the given weights.
#[must_use]
pub fn weights_source(weights: &[Weight; PARAM_COUNT]) -> String {
    let mut out = String::from(
        "//! Evaluation weights: a middlegame and an endgame value for each term.\n\
         //!\n\
         //! `chess dev texel` writes this file. `terms.rs` gives the layout.\n\
         \n\
         use super::terms::PARAM_COUNT;\n",
    );
    for (array, phase) in [("MG", "Middlegame"), ("EG", "Endgame")] {
        writeln_to(
            &mut out,
            format_args!("\n/// {phase} weights.\n#[rustfmt::skip]"),
        );
        writeln_to(
            &mut out,
            format_args!("pub(super) const {array}: [i16; PARAM_COUNT] = ["),
        );
        for (name, start, len) in GROUPS {
            writeln_to(&mut out, format_args!("    // {name}"));
            for row in weights[start..start + len].chunks(8) {
                let cells: Vec<String> = row
                    .iter()
                    .map(|x| format!("{:5},", if array == "MG" { x.mg } else { x.eg }))
                    .collect();
                writeln_to(&mut out, format_args!("   {}", cells.join("")));
            }
        }
        out.push_str("];\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_groups_cover_all_weights() {
        let mut next = 0;
        for (name, start, len) in GROUPS {
            assert_eq!(
                start, next,
                "{name} starts at the end of the previous group"
            );
            next += len;
        }
        assert_eq!(next, PARAM_COUNT);
    }

    #[test]
    fn test_weights_file_matches_writer() {
        // weights.rs must be in the format that the tuner writes, so that a tuning run changes
        // only the numbers.
        let source = include_str!("weights.rs");
        assert_eq!(source, weights_source(&WEIGHTS));
    }
}
