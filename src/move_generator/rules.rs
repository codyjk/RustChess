//! Check, checkmate, and game ending rules.
//!
//! These rules use move generation only. Move generation, evaluation, search, and the
//! game engine use them.

use super::MoveGenerator;
use crate::board::Board;
use crate::board::color::Color;
use crate::board::piece::Piece;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameEnding {
    Checkmate,
    Stalemate,
    Draw,
}

#[inline(always)]
pub fn current_player_is_in_check(board: &Board, move_generator: &MoveGenerator) -> bool {
    let current_player = board.turn();
    player_is_in_check(board, move_generator, current_player)
}

#[inline(always)]
pub fn player_is_in_check(board: &Board, move_generator: &MoveGenerator, player: Color) -> bool {
    let king = board.pieces(player).locate(Piece::King);
    let attacked_squares = move_generator.get_attack_targets(board, player.opposite());

    king.overlaps(attacked_squares)
}

#[inline(always)]
pub fn player_is_in_checkmate(
    board: &mut Board,
    move_generator: &MoveGenerator,
    player: Color,
) -> bool {
    let candidates = move_generator.generate_moves(board, player);
    let check = player_is_in_check(board, move_generator, player);
    check && candidates.is_empty()
}

/// Returns the game ending state if the game has ended, otherwise returns None.
///
/// `position_history` is used for threefold repetition detection when called from
/// the game loop (pass `&[]` during search where game history is unavailable).
#[inline(always)]
pub fn game_ending(
    board: &mut Board,
    move_generator: &MoveGenerator,
    current_turn: Color,
    position_history: &[u64],
) -> Option<GameEnding> {
    if board.halfmove_clock().value() >= 100 {
        return Some(GameEnding::Draw);
    }

    // Threefold repetition: if the current position has appeared 3+ times in game history
    if !position_history.is_empty() {
        let current_hash = board.current_position_hash();
        let count = position_history
            .iter()
            .filter(|&&h| h == current_hash)
            .count();
        if count >= 3 {
            return Some(GameEnding::Draw);
        }
    }

    let candidates = move_generator.generate_moves(board, current_turn);
    let check = current_player_is_in_check(board, move_generator);

    if candidates.is_empty() {
        if check {
            return Some(GameEnding::Checkmate);
        } else {
            return Some(GameEnding::Stalemate);
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::castle_rights::CastleRights;
    use crate::chess_position;

    #[test]
    fn test_game_ending_stalemate() {
        // Black king on A8, White queen on B6 -- Black has no legal moves, not in check
        let mut board = chess_position! {
            k.......
            ........
            .Q......
            ........
            ........
            ........
            ........
            ....K...
        };
        board.set_turn(Color::Black);
        board.lose_castle_rights(CastleRights::all());

        let ending = game_ending(&mut board, &MoveGenerator::default(), Color::Black, &[]);
        assert!(matches!(ending, Some(GameEnding::Stalemate)));
    }

    #[test]
    fn test_game_ending_checkmate() {
        // Black king on H8, White queen on G7 delivers check, White king on F7 supports
        let mut board = chess_position! {
            .......k
            .....KQ.
            ........
            ........
            ........
            ........
            ........
            ........
        };
        board.set_turn(Color::Black);
        board.lose_castle_rights(CastleRights::all());

        let ending = game_ending(&mut board, &MoveGenerator::default(), Color::Black, &[]);
        assert!(matches!(ending, Some(GameEnding::Checkmate)));
    }

    #[test]
    fn test_player_is_in_check() {
        let move_generator = MoveGenerator::default();
        let mut board = chess_position! {
            .......k
            .....ppp
            ........
            ...b....
            ........
            ........
            .Q......
            K......q
        };
        board.lose_castle_rights(CastleRights::all());
        board.set_turn(Color::White);

        assert!(player_is_in_check(&board, &move_generator, Color::White));
        assert!(!player_is_in_check(&board, &move_generator, Color::Black));
    }

    #[test]
    fn test_player_is_in_checkmate() {
        let move_generator = MoveGenerator::default();
        let mut board = chess_position! {
            .......k
            ........
            ........
            ........
            ........
            ........
            PPP.....
            .K.....r
        };
        board.lose_castle_rights(CastleRights::all());
        board.set_turn(Color::White);

        assert!(player_is_in_checkmate(
            &mut board,
            &move_generator,
            Color::White
        ));
        assert!(!player_is_in_checkmate(
            &mut board,
            &move_generator,
            Color::Black
        ));
    }

    #[test]
    fn test_player_is_in_checkmate_needs_check_and_no_moves() {
        let move_generator = MoveGenerator::default();

        // Stalemate: Black has no legal moves, but Black is not in check.
        let mut stalemate = chess_position! {
            k.......
            ........
            .Q......
            ........
            ........
            ........
            ........
            ....K...
        };
        stalemate.lose_castle_rights(CastleRights::all());
        assert!(!player_is_in_check(
            &stalemate,
            &move_generator,
            Color::Black
        ));
        assert!(
            move_generator
                .generate_moves(&mut stalemate, Color::Black)
                .is_empty()
        );
        assert!(!player_is_in_checkmate(
            &mut stalemate,
            &move_generator,
            Color::Black
        ));

        // Check with an escape: the White rook gives check, but the Black king can move.
        let mut check = chess_position! {
            ....k...
            ........
            ........
            ........
            ........
            ........
            ........
            K...R...
        };
        check.lose_castle_rights(CastleRights::all());
        assert!(player_is_in_check(&check, &move_generator, Color::Black));
        assert!(!player_is_in_checkmate(
            &mut check,
            &move_generator,
            Color::Black
        ));
    }

    #[test]
    fn test_game_ending_none_at_starting_position() {
        let mut board = Board::default();
        let ending = game_ending(&mut board, &MoveGenerator::default(), Color::White, &[]);
        assert!(ending.is_none());
    }

    #[test]
    fn test_game_ending_draw_by_fifty_move_rule() {
        let fen = "4k3/8/8/8/8/8/8/4K2R w - - 100 80";
        let mut board: Board = fen.parse().unwrap();
        let ending = game_ending(&mut board, &MoveGenerator::default(), Color::White, &[]);
        assert!(matches!(ending, Some(GameEnding::Draw)));

        let fen = "4k3/8/8/8/8/8/8/4K2R w - - 99 80";
        let mut board: Board = fen.parse().unwrap();
        let ending = game_ending(&mut board, &MoveGenerator::default(), Color::White, &[]);
        assert!(ending.is_none());
    }

    #[test]
    fn test_game_ending_draw_by_threefold_repetition() {
        let mut board = Board::default();
        let hash = board.current_position_hash();
        let move_generator = MoveGenerator::default();

        let ending = game_ending(&mut board, &move_generator, Color::White, &[hash, 1, hash]);
        assert!(ending.is_none());

        let history = [hash, 1, hash, 2, hash];
        let ending = game_ending(&mut board, &move_generator, Color::White, &history);
        assert!(matches!(ending, Some(GameEnding::Draw)));
    }

    #[test]
    fn test_current_player_is_in_check_uses_side_to_move() {
        let move_generator = MoveGenerator::default();
        let mut board = chess_position! {
            ....k...
            ........
            ........
            ........
            ........
            ........
            ........
            ....K..r
        };
        board.lose_castle_rights(CastleRights::all());

        board.set_turn(Color::White);
        assert!(current_player_is_in_check(&board, &move_generator));

        board.set_turn(Color::Black);
        assert!(!current_player_is_in_check(&board, &move_generator));
    }
}
