//! Generates the Zobrist hash tables.

use std::fs::File;
use std::io::{BufWriter, Write};

use crate::random_number_generator::generate_random_u64;

// https://www.chessprogramming.org/Zobrist_Hashing

const PIECES: [&str; 6] = ["pawn", "rook", "knight", "bishop", "king", "queen"];
const SQUARES: usize = 64;

/// Generates three tables of random u64s for Zobrist hashing and writes them to a file
/// that is included in the project's primary module.
///
/// # Errors
///
/// Returns an error if `out` cannot be written.
pub fn write_zobrist_tables(out: &mut BufWriter<File>) -> std::io::Result<()> {
    // Generate ZOBRIST_PIECES_TABLE
    let zobrist_table: [[[u64; 2]; SQUARES]; PIECES.len()] = std::array::from_fn(|_| {
        std::array::from_fn(|_| std::array::from_fn(|_| generate_random_u64()))
    });

    // Generate ZOBRIST_CASTLING_RIGHTS_TABLE
    let zobrist_castling_rights: [u64; 16] = std::array::from_fn(|_| generate_random_u64());

    // Generate ZOBRIST_EN_PASSANT_TABLE
    let zobrist_en_passant: [u64; SQUARES] = std::array::from_fn(|_| generate_random_u64());

    // Write the generated values into a format that can be used in a Rust module
    writeln!(out, "#[rustfmt::skip]")?;
    writeln!(
        out,
        "pub const ZOBRIST_PIECES_TABLE: [[[u64; 2]; 64]; 6] = ["
    )?;
    for (piece_name, piece_table) in PIECES.iter().zip(&zobrist_table) {
        writeln!(out, "    [  // {piece_name}")?;
        for (square_index, [first, second]) in piece_table.iter().enumerate() {
            writeln!(
                out,
                "        [{first}, {second}],  // Square {square_index}"
            )?;
        }
        writeln!(out, "    ],")?;
    }
    writeln!(out, "];")?;

    writeln!(out, "\n#[rustfmt::skip]")?;
    writeln!(
        out,
        "pub const ZOBRIST_CASTLING_RIGHTS_TABLE: [u64; 16] = ["
    )?;
    for rights in &zobrist_castling_rights {
        writeln!(out, "    {rights},")?;
    }
    writeln!(out, "];")?;

    writeln!(out, "\n#[rustfmt::skip]")?;
    writeln!(out, "pub const ZOBRIST_EN_PASSANT_TABLE: [u64; 64] = [")?;
    for ep_square in &zobrist_en_passant {
        writeln!(out, "    {ep_square},")?;
    }
    writeln!(out, "];")?;

    // Generate ZOBRIST_TURN
    let zobrist_turn = generate_random_u64();
    writeln!(out)?;
    writeln!(out, "pub const ZOBRIST_TURN: u64 = {zobrist_turn};")?;

    Ok(())
}
