//! Board state tests.

use common::bitboard::*;

use super::*;

#[test]
fn test_board_fen_methods_round_trip() {
    let fen = "r3k2r/pp3ppp/2n5/3pP3/8/8/PPP2PPP/R3K2R w Kq d6 0 12";
    let board: Board = fen.parse().unwrap();
    assert_eq!(board.to_fen(), fen);
    assert_eq!(Board::default().to_fen(), fen::STARTING_POSITION_FEN);
}

#[test]
fn test_board_display_renders_grid_and_turn() {
    let mut board = Board::new();
    board.put(Square::A1, Piece::King, Color::White).unwrap();

    let expected = concat!(
        "    a   b   c   d   e   f   g   h\n",
        "  ┌───┬───┬───┬───┬───┬───┬───┬───┐\n",
        "8 │ · │   │ · │   │ · │   │ · │   │ 8\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "7 │   │ · │   │ · │   │ · │   │ · │ 7\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "6 │ · │   │ · │   │ · │   │ · │   │ 6\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "5 │   │ · │   │ · │   │ · │   │ · │ 5\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "4 │ · │   │ · │   │ · │   │ · │   │ 4\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "3 │   │ · │   │ · │   │ · │   │ · │ 3\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "2 │ · │   │ · │   │ · │   │ · │   │ 2\n",
        "  ├───┼───┼───┼───┼───┼───┼───┼───┤\n",
        "1 │ ♚ │ · │   │ · │   │ · │   │ · │ 1\n",
        "  └───┴───┴───┴───┴───┴───┴───┴───┘\n",
        "    a   b   c   d   e   f   g   h\n",
        "\n",
        "Turn: white\n"
    );
    assert_eq!(board.to_string(), expected);
}

#[test]
fn test_board_display_has_no_terminal_control_codes() {
    let rendered = Board::default().to_string();
    assert!(!rendered.contains('\u{1b}'));
}
