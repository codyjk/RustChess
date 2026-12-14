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

/// Applies moves given in UCI notation, and switches the side to move after each one.
fn play(board: &mut Board, moves: &[&str]) -> Vec<crate::chess_move::chess_move::ChessMove> {
    let move_generator = crate::move_generator::MoveGenerator::default();
    moves
        .iter()
        .map(|uci| {
            let turn = board.turn();
            let chess_move = move_generator
                .generate_moves(board, turn)
                .into_iter()
                .find(|m| m.to_uci() == *uci)
                .unwrap_or_else(|| panic!("{uci} is legal"));
            chess_move.apply(board).unwrap();
            board.toggle_turn();
            chess_move
        })
        .collect()
}

#[test]
fn test_repetition_after_knight_moves_back() {
    let mut board = Board::default();
    assert!(!board.is_repetition());
    play(&mut board, &["g1f3", "g8f6", "f3g1"]);
    assert!(
        !board.is_repetition(),
        "the side to move differs from the start position"
    );
    play(&mut board, &["f6g8"]);
    assert!(
        board.is_repetition(),
        "the start position again, with white to move"
    );
}

#[test]
fn test_pawn_move_ends_repetition_window() {
    // The position after 1. e4 e5 has an en passant square, so the shuffle starts after 2. Nf3
    // Nf6.
    let mut board = Board::default();
    play(
        &mut board,
        &[
            "g1f3", "g8f6", "f3g1", "f6g8", "e2e4", "e7e5", "g1f3", "g8f6",
        ],
    );
    assert!(!board.is_repetition());
    play(&mut board, &["f3g1", "f6g8", "g1f3", "g8f6"]);
    assert!(board.is_repetition(), "the position after 2. Nf3 Nf6 again");
}

#[test]
fn test_undo_restores_position_history() {
    let mut board = Board::default();
    let moves = play(&mut board, &["g1f3", "g8f6", "f3g1", "f6g8"]);
    assert!(board.is_repetition());
    board.toggle_turn();
    moves[3].undo(&mut board).unwrap();
    assert!(!board.is_repetition());
    play(&mut board, &["f6g8"]);
    assert!(board.is_repetition());
}

#[test]
fn test_null_move_marker_stops_repetition_scan() {
    fn null_move(board: &mut Board) {
        board.push_null_move_history();
        board.push_en_passant_target(None);
        board.toggle_turn();
    }
    // Nf3, null, Ng1, null: the start position again with white to move, but only because of
    // the null moves. It is not a repetition. The halfmove clock starts at 10, so that the scan
    // can reach the start position.
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 10 1";
    let mut board: Board = start.parse().unwrap();
    play(&mut board, &["g1f3"]);
    null_move(&mut board);
    play(&mut board, &["f3g1"]);
    null_move(&mut board);
    let start_hash = start.parse::<Board>().unwrap().current_position_hash();
    assert_eq!(board.current_position_hash(), start_hash);
    assert!(!board.is_repetition());
}
