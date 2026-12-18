//! The JSON messages between the browser and the web server.
//!
//! The server is the authority on the game. It sends the legal moves, so the browser does not need
//! the chess rules. Each state has a version number. A request that changes the game sends the
//! version that it saw, and the server rejects it if the game changed since then.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::board::color::Color;
use crate::game::snapshot::{GameSnapshot, SnapshotMove};
use crate::move_generator::GameEnding;

/// A side of the board in JSON: `"white"` or `"black"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    White,
    Black,
}

impl From<Color> for Side {
    fn from(color: Color) -> Self {
        match color {
            Color::White => Side::White,
            Color::Black => Side::Black,
        }
    }
}

impl From<Side> for Color {
    fn from(side: Side) -> Self {
        match side {
            Side::White => Color::White,
            Side::Black => Color::Black,
        }
    }
}

/// The side that the player chooses for a new game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SideChoice {
    White,
    Black,
    Random,
}

impl FromStr for SideChoice {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "white" => Ok(SideChoice::White),
            "black" => Ok(SideChoice::Black),
            "random" => Ok(SideChoice::Random),
            _ => Err(format!(
                "invalid side {text:?}; options are: white, black, random"
            )),
        }
    }
}

impl SideChoice {
    /// Returns the side. `Random` selects one side at random each time.
    pub fn resolve(self) -> Color {
        match self {
            SideChoice::White => Color::White,
            SideChoice::Black => Color::Black,
            SideChoice::Random => Color::random(),
        }
    }
}

/// The state of the game, as `GET /api/state` returns it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    /// Goes up by 1 each time the state changes.
    pub version: u64,
    /// The side of the player. The engine plays the other side.
    pub player: Side,
    /// True while the engine searches for its move.
    pub thinking: bool,
    pub status: Status,
    /// The winner after a checkmate.
    pub winner: Option<Side>,
    /// The side to move.
    pub turn: Side,
    pub in_check: bool,
    /// The current position, in FEN notation.
    pub fen: String,
    /// The start position of the game, in FEN notation.
    pub start_fen: String,
    /// The legal moves of the side to move. The list is empty when the game ended.
    pub legal_moves: Vec<Move>,
    /// The moves of the game, oldest first.
    pub history: Vec<HistoryMove>,
    /// The name of the opening, if the opening book knows the line.
    pub opening: Option<String>,
}

/// Whether the game continues, and how it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Playing,
    Checkmate,
    Stalemate,
    Draw,
}

/// A move. Squares are in algebraic notation, for example `"e2"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub from: String,
    pub to: String,
    /// The new piece of a promotion: `"q"`, `"r"`, `"b"`, or `"n"`.
    pub promotion: Option<String>,
    /// The move in UCI notation, for example `"e7e8q"`.
    pub uci: String,
    /// The move in standard algebraic notation, for example `"exd8=Q+"`.
    pub san: String,
}

/// A move of the game, with the engine score after it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryMove {
    #[serde(flatten)]
    pub played: Move,
    /// The engine score in centipawns, from White's point of view, if the engine had one.
    pub score: Option<i16>,
}

/// `POST /api/move`: the player makes a move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveRequest {
    /// The move in UCI notation, for example `"e2e4"` or `"e7e8q"`.
    pub uci: String,
    /// The version of the state that the player saw.
    pub version: u64,
}

/// `POST /api/undo`: the player takes back the last move of each side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoRequest {
    /// The version of the state that the player saw.
    pub version: u64,
}

/// `POST /api/new`: the player starts a new game. A missing field keeps the value of the last
/// game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewGameRequest {
    pub player: Option<SideChoice>,
    /// The start position, in FEN notation.
    pub fen: Option<String>,
}

/// The body of an error reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorReply {
    pub error: String,
    /// The current state, so that the browser can show it at once.
    pub state: Option<GameState>,
}

impl Move {
    fn from_snapshot(snapshot_move: &SnapshotMove) -> Self {
        Self {
            from: snapshot_move.from.to_algebraic().to_string(),
            to: snapshot_move.to.to_algebraic().to_string(),
            promotion: snapshot_move.uci.get(4..5).map(str::to_string),
            uci: snapshot_move.uci.clone(),
            san: snapshot_move.san.clone(),
        }
    }
}

impl GameState {
    /// Makes the JSON state from a snapshot of the game.
    pub fn new(snapshot: &GameSnapshot, version: u64, player: Color, thinking: bool) -> Self {
        let status = match snapshot.ending {
            None => Status::Playing,
            Some(GameEnding::Checkmate) => Status::Checkmate,
            Some(GameEnding::Stalemate) => Status::Stalemate,
            Some(GameEnding::Draw) => Status::Draw,
        };
        let winner = (status == Status::Checkmate).then(|| snapshot.turn.opposite().into());
        Self {
            version,
            player: player.into(),
            thinking,
            status,
            winner,
            turn: snapshot.turn.into(),
            in_check: snapshot.in_check,
            fen: snapshot.fen.clone(),
            start_fen: snapshot.start_fen.clone(),
            legal_moves: snapshot
                .legal_moves
                .iter()
                .map(Move::from_snapshot)
                .collect(),
            history: snapshot
                .history
                .iter()
                .map(|played| HistoryMove {
                    played: Move::from_snapshot(&played.played),
                    score: played.score,
                })
                .collect(),
            opening: snapshot.opening.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::game::engine::Engine;

    #[test]
    fn test_state_json() {
        let mut engine = Engine::new();
        engine.make_move_uci("e2e4").unwrap();
        let state = GameState::new(&GameSnapshot::of(&mut engine), 3, Color::Black, false);
        let value = serde_json::to_value(&state).unwrap();

        assert_eq!(value["version"], 3);
        assert_eq!(value["player"], "black");
        assert_eq!(value["turn"], "black");
        assert_eq!(value["status"], "playing");
        assert_eq!(value["winner"], serde_json::Value::Null);
        assert_eq!(
            value["history"][0],
            json!({"from": "e2", "to": "e4", "promotion": null, "uci": "e2e4", "san": "e4",
                   "score": null})
        );
        assert_eq!(value["legal_moves"].as_array().unwrap().len(), 20);
    }

    #[test]
    fn test_checkmate_names_the_winner() {
        let mut engine = Engine::new();
        for uci in ["f2f3", "e7e5", "g2g4", "d8h4"] {
            engine.make_move_uci(uci).unwrap();
        }
        let state = GameState::new(&GameSnapshot::of(&mut engine), 0, Color::White, false);
        assert_eq!(state.status, Status::Checkmate);
        assert_eq!(state.winner, Some(Side::Black));
    }

    #[test]
    fn test_promotion_move_json() {
        let mut engine: Engine = Engine::with_config(crate::game::engine::EngineConfig {
            search_depth: 1,
            starting_position: "8/4P3/8/8/8/k7/8/K7 w - - 0 1".parse().unwrap(),
        });
        let state = GameState::new(&GameSnapshot::of(&mut engine), 0, Color::White, false);
        let knight = state.legal_moves.iter().find(|m| m.uci == "e7e8n").unwrap();
        assert_eq!(knight.promotion.as_deref(), Some("n"));
        assert_eq!(knight.san, "e8=N");
    }

    #[test]
    fn test_requests_parse() {
        let request: MoveRequest = serde_json::from_str(r#"{"uci":"e2e4","version":7}"#).unwrap();
        assert_eq!(request.version, 7);
        let request: NewGameRequest = serde_json::from_str(r#"{"player":"random"}"#).unwrap();
        assert_eq!(request.player, Some(SideChoice::Random));
        assert_eq!(request.fen, None);
        assert!(serde_json::from_str::<NewGameRequest>(r#"{"player":"green"}"#).is_err());
    }
}
