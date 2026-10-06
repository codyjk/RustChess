//! Text rendering of the board, and the `chess_position!` test macro.

use std::fmt;

use common::bitboard::Square;

use super::Board;

impl Board {
    /// Writes the board grid with file and rank labels. Rank 8 is at the top.
    ///
    /// # Errors
    ///
    /// Returns an error if `out` returns an error. Writes to a `String` do not fail.
    pub fn write_grid(&self, out: &mut impl fmt::Write) -> fmt::Result {
        writeln!(out, "    a   b   c   d   e   f   g   h")?;
        writeln!(out, "  ┌───┬───┬───┬───┬───┬───┬───┬───┐")?;

        for rank in (0..8u8).rev() {
            write!(out, "{} │", rank + 1)?;
            for file in 0..8u8 {
                let square = Square::from_rank_file(rank, file);
                match self.get(square) {
                    Some((piece, color)) => {
                        write!(out, " {} │", piece.to_unicode_piece_char(color))?
                    }
                    None => {
                        let empty = if (rank + file) % 2 == 0 { " " } else { "·" };
                        write!(out, " {empty} │")?
                    }
                }
            }
            writeln!(out, " {}", rank + 1)?;

            if rank > 0 {
                writeln!(out, "  ├───┼───┼───┼───┼───┼───┼───┼───┤")?;
            } else {
                writeln!(out, "  └───┴───┴───┴───┴───┴───┴───┴───┘")?;
            }
        }

        writeln!(out, "    a   b   c   d   e   f   g   h")
    }
}

impl fmt::Display for Board {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_grid(f)?;
        write!(f, "\nTurn: {}\n", self.turn())
    }
}

#[macro_export]
macro_rules! chess_position {
    ($($piece:tt)*) => {{
        let mut board = Board::new();
        // Convert all input tokens to a string and filter out whitespace characters.
        let pieces: Vec<_> = stringify!($($piece)*)
            .chars()
            .filter(|&c| !c.is_whitespace())
            .collect();
        // Ensure we have exactly 64 squares
        assert_eq!(pieces.len(), 64, "Invalid number of squares. Expected 64, got {}", pieces.len());
        // Iterate over the remaining characters and set up the board.
        for (i, &c) in pieces.iter().enumerate().rev() {
            if c != '.' {
                // Map character to corresponding piece and color.
                let (piece, color) = match c {
                    'K' => (Piece::King, Color::White),
                    'Q' => (Piece::Queen, Color::White),
                    'R' => (Piece::Rook, Color::White),
                    'B' => (Piece::Bishop, Color::White),
                    'N' => (Piece::Knight, Color::White),
                    'P' => (Piece::Pawn, Color::White),
                    'k' => (Piece::King, Color::Black),
                    'q' => (Piece::Queen, Color::Black),
                    'r' => (Piece::Rook, Color::Black),
                    'b' => (Piece::Bishop, Color::Black),
                    'n' => (Piece::Knight, Color::Black),
                    'p' => (Piece::Pawn, Color::Black),
                    _ => panic!("Invalid character in chess position"),
                };
                // The macro input is from white's perspective, so the bottom
                // left character is A1 (rather than the first character in the
                // sequence). So we need to transpose the sequence back to the
                // correct order.
                let row = i / 8;
                let col = i % 8;
                let transposed_row = 7 - row;
                let square_num = (8 * transposed_row + col) as u8;
                board.put(common::bitboard::square::Square::new(square_num), piece, color).unwrap();
            }
        }
        board
    }};
}
