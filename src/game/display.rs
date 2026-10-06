//! Terminal frame rendering for the game loop.

use crossterm::cursor::MoveTo;
use crossterm::terminal::{Clear, ClearType};
use crossterm::Command;

use crate::board::{color::Color, Board};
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

    pub fn clear(&mut self) {
        self.buffer.clear();
        MoveTo(0, 0).write_ansi(&mut self.buffer).unwrap();
        Clear(ClearType::All).write_ansi(&mut self.buffer).unwrap();
    }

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
            self.buffer.push_str(&format!("Opening: {}\n", opening));
        }

        // Game info
        self.buffer.push_str(&format!("Turn: {}\n", current_turn));

        if let Some((_mv, notation)) = last_move {
            self.buffer.push_str(&format!("Last move: {}\n", notation));
        }

        if let Some(stats) = stats {
            self.buffer.push_str(&format!("\n{}\n", stats));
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

    use crate::chess_move::standard::StandardChessMove;
    use crate::std_move;

    use super::*;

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

        let expected = format!(
            "{}{}\nOpening: Opening X\nTurn: white\n\nstats\n",
            CLEAR_SCREEN, STARTING_GRID
        );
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

        let expected = format!(
            "{}{}\nTurn: black\nLast move: e4\n",
            CLEAR_SCREEN, STARTING_GRID
        );
        assert_eq!(display.buffer(), expected);
    }

    #[test]
    fn test_render_game_state_minimal_output() {
        let mut display = GameDisplay::new();
        display.render_game_state(&Board::default(), Color::Black, None, None, None);

        let expected = format!("{}{}\nTurn: black\n", CLEAR_SCREEN, STARTING_GRID);
        assert_eq!(display.buffer(), expected);
    }
}
