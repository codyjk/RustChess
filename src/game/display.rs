//! Terminal frame rendering for the game loop.

use std::fmt::Write;

use crossterm::Command;
use crossterm::cursor::MoveTo;
use crossterm::terminal::{Clear, ClearType};

use crate::board::Board;
use crate::board::color::Color;
use crate::chess_move::chess_move::ChessMove;

pub struct GameDisplay {
    buffer: String,
}

impl Default for GameDisplay {
    fn default() -> Self {
        Self {
            buffer: String::with_capacity(2048),
        }
    }
}

impl GameDisplay {
    pub fn new() -> Self {
        Self::default()
    }

    #[expect(clippy::missing_panics_doc, reason = "writes to a String do not fail")]
    pub fn clear(&mut self) {
        self.buffer.clear();
        MoveTo(0, 0).write_ansi(&mut self.buffer).unwrap();
        Clear(ClearType::All).write_ansi(&mut self.buffer).unwrap();
    }

    /// Writes the game screen to the buffer, then prints the buffer to stdout.
    ///
    /// # Panics
    ///
    /// Panics if stdout cannot be written.
    pub fn render_game_state(
        &mut self,
        board: &Board,
        current_turn: Color,
        last_move: Option<(&ChessMove, &str)>,
        stats: Option<&str>,
        opening_name: Option<&str>,
    ) {
        self.clear();

        board
            .write_grid(&mut self.buffer)
            .expect("writing to a String cannot fail");
        self.buffer.push('\n');

        // Opening name
        if let Some(opening) = opening_name {
            writeln!(self.buffer, "Opening: {opening}").unwrap();
        }

        // Game info
        writeln!(self.buffer, "Turn: {current_turn}").unwrap();

        if let Some((_mv, notation)) = last_move {
            writeln!(self.buffer, "Last move: {notation}").unwrap();
        }

        if let Some(stats) = stats {
            write!(self.buffer, "\n{stats}\n").unwrap();
        }

        // Print the complete frame
        print!("{}", self.buffer);
    }

    pub fn buffer(self) -> String {
        self.buffer
    }
}

#[cfg(test)]
mod tests {
    use common::bitboard::Square;

    use super::*;
    use crate::chess_move::standard::StandardChessMove;
    use crate::std_move;

    /// Moves the cursor to the top left corner, then clears the screen.
    const CLEAR_SCREEN: &str = "\x1b[1;1H\x1b[2J";

    const STARTING_GRID: &str = concat!(
        "    a   b   c   d   e   f   g   h\n",
        "  ┌───┬───┬───┬───┬───┬───┬───┬───┐\n",
        "8 │ ♜ │ ♞ │ ♝ │ ♛ │ ♚ │ ♝ │ ♞ │ ♜ │ 8\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "7 │ ♟ │ ♟ │ ♟ │ ♟ │ ♟ │ ♟ │ ♟ │ ♟ │ 7\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "6 │ · │   │ · │   │ · │   │ · │   │ 6\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "5 │   │ · │   │ · │   │ · │   │ · │ 5\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "4 │ · │   │ · │   │ · │   │ · │   │ 4\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "3 │   │ · │   │ · │   │ · │   │ · │ 3\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "2 │ ♟ │ ♟ │ ♟ │ ♟ │ ♟ │ ♟ │ ♟ │ ♟ │ 2\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "1 │ ♜ │ ♞ │ ♝ │ ♛ │ ♚ │ ♝ │ ♞ │ ♜ │ 1\n",
        "  └───┴───┴───┴───┴───┴───┴───┴───┘\n",
        "    a   b   c   d   e   f   g   h\n"
    );

    #[test]
    fn test_render_game_state_output() {
        let mut display = GameDisplay::new();
        display.render_game_state(
            &Board::default(),
            Color::White,
            None,
            Some("stats"),
            Some("Opening X"),
        );

        let expected =
            format!("{CLEAR_SCREEN}{STARTING_GRID}\nOpening: Opening X\nTurn: white\n\nstats\n");
        assert_eq!(display.buffer(), expected);
    }

    #[test]
    fn test_render_game_state_shows_last_move() {
        let last_move = std_move!(Square::E2, Square::E4);
        let mut display = GameDisplay::new();
        display.render_game_state(
            &Board::default(),
            Color::Black,
            Some((&last_move, "e4")),
            None,
            None,
        );

        let expected = format!("{CLEAR_SCREEN}{STARTING_GRID}\nTurn: black\nLast move: e4\n");
        assert_eq!(display.buffer(), expected);
    }

    #[test]
    fn test_render_game_state_minimal_output() {
        let mut display = GameDisplay::new();
        display.render_game_state(&Board::default(), Color::Black, None, None, None);

        let expected = format!("{CLEAR_SCREEN}{STARTING_GRID}\nTurn: black\n");
        assert_eq!(display.buffer(), expected);
    }
}
