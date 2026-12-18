//! A read-only view of a game, for user interfaces.
//!
//! A snapshot has all the data that a UI needs to show a position and to accept a move. The UI
//! does not need to know the chess rules: the snapshot lists the legal moves.

use common::bitboard::Square;

use crate::board::color::Color;
use crate::board::piece::Piece;
use crate::chess_move::chess_move::ChessMove;
use crate::game::engine::Engine;
use crate::move_generator::GameEnding;

/// The state of a game at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSnapshot {
    /// The start position of the game, in FEN notation.
    pub start_fen: String,
    /// The current position, in FEN notation.
    pub fen: String,
    /// The side to move.
    pub turn: Color,
    /// True if the side to move is in check.
    pub in_check: bool,
    /// How the game ended, or `None` if it did not end. After a checkmate, the side to move lost.
    pub ending: Option<GameEnding>,
    /// The legal moves of the side to move. The list is empty when the game ended.
    pub legal_moves: Vec<SnapshotMove>,
    /// The moves of the game, oldest first.
    pub history: Vec<PlayedMove>,
    /// The name of the opening, if the opening book knows the line.
    pub opening: Option<String>,
}

/// A move in a snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotMove {
    pub from: Square,
    pub to: Square,
    /// The new piece of a pawn promotion.
    pub promotion: Option<Piece>,
    /// The move in UCI notation, for example `e2e4` or `e7e8q`.
    pub uci: String,
    /// The move in standard algebraic notation, for example `Nf3` or `exd8=Q+`.
    pub san: String,
}

/// A move that a side played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayedMove {
    pub played: SnapshotMove,
    /// The engine score after the move, in centipawns from White's point of view, if the engine
    /// had one.
    pub score: Option<i16>,
}

impl SnapshotMove {
    fn new(chess_move: &ChessMove, san: &str) -> Self {
        Self {
            from: chess_move.from_square(),
            to: chess_move.to_square(),
            promotion: match chess_move {
                ChessMove::PawnPromotion(promotion) => Some(promotion.promote_to_piece()),
                _ => None,
            },
            uci: chess_move.to_uci(),
            san: san.to_string(),
        }
    }
}

impl GameSnapshot {
    /// Makes a snapshot of the game in `engine`. It needs `&mut` because move generation uses the
    /// board as scratch space. The game does not change.
    pub fn of(engine: &mut Engine) -> Self {
        let ending = engine.check_game_over();
        let legal_moves = if ending.is_some() {
            Vec::new()
        } else {
            engine
                .get_valid_moves()
                .iter()
                .map(|(chess_move, san)| SnapshotMove::new(chess_move, san))
                .collect()
        };
        let history = engine
            .move_history()
            .iter()
            .map(|entry| PlayedMove {
                played: SnapshotMove::new(&entry.chess_move, &entry.notation),
                score: entry.score,
            })
            .collect();
        Self {
            start_fen: engine.record().start_fen,
            fen: engine.board().to_fen(),
            turn: engine.board().turn(),
            in_check: engine.is_in_check(),
            ending,
            legal_moves,
            history,
            opening: engine.get_book_line_name(),
        }
    }
}

#[cfg(test)]
mod tests {
    use common::bitboard::{E2, E4, E7, E8};

    use super::*;
    use crate::board::fen::STARTING_POSITION_FEN;
    use crate::game::engine::EngineConfig;

    fn engine_at(fen: &str) -> Engine {
        Engine::with_config(EngineConfig {
            search_depth: 1,
            starting_position: fen.parse().unwrap(),
        })
    }

    #[test]
    fn test_snapshot_of_the_start_position() {
        let snapshot = GameSnapshot::of(&mut Engine::new());
        assert_eq!(snapshot.fen, STARTING_POSITION_FEN);
        assert_eq!(snapshot.start_fen, STARTING_POSITION_FEN);
        assert_eq!(snapshot.turn, Color::White);
        assert!(!snapshot.in_check);
        assert_eq!(snapshot.ending, None);
        assert_eq!(snapshot.legal_moves.len(), 20);
        assert!(snapshot.history.is_empty());
        let e4 = snapshot
            .legal_moves
            .iter()
            .find(|m| m.uci == "e2e4")
            .unwrap();
        assert_eq!((e4.from, e4.to, e4.promotion), (E2, E4, None));
        assert_eq!(e4.san, "e4");
    }

    #[test]
    fn test_snapshot_lists_each_promotion_piece() {
        let snapshot = GameSnapshot::of(&mut engine_at("8/4P3/8/8/8/k7/8/K7 w - - 0 1"));
        let mut promotions: Vec<&str> = snapshot
            .legal_moves
            .iter()
            .filter(|m| m.from == E7 && m.to == E8)
            .map(|m| m.uci.as_str())
            .collect();
        promotions.sort_unstable();
        assert_eq!(promotions, ["e7e8b", "e7e8n", "e7e8q", "e7e8r"]);
    }

    #[test]
    fn test_snapshot_has_the_history_and_the_opening() {
        let mut engine = Engine::new();
        for uci in ["e2e4", "c7c5"] {
            engine.make_move_uci(uci).unwrap();
        }
        let snapshot = GameSnapshot::of(&mut engine);
        let sans: Vec<&str> = snapshot
            .history
            .iter()
            .map(|m| m.played.san.as_str())
            .collect();
        assert_eq!(sans, ["e4", "c5"]);
        assert_eq!(snapshot.opening.as_deref(), Some("Sicilian Defense"));
    }

    #[test]
    fn test_snapshot_after_checkmate() {
        // Fool's mate: Black mates White.
        let mut engine = Engine::new();
        for uci in ["f2f3", "e7e5", "g2g4", "d8h4"] {
            engine.make_move_uci(uci).unwrap();
        }
        let snapshot = GameSnapshot::of(&mut engine);
        assert_eq!(snapshot.turn, Color::White);
        assert!(snapshot.in_check);
        assert_eq!(snapshot.ending, Some(GameEnding::Checkmate));
        assert!(snapshot.legal_moves.is_empty());
        assert_eq!(snapshot.history.last().unwrap().played.san, "Qh4#");
    }
}
