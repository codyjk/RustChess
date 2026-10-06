//! Game modes: human against computer, computer against computer, and human against human.

use std::time::Duration;

use crate::board::color::Color;
use crate::chess_move::chess_move::ChessMove;
use crate::game::display::GameDisplay;
use crate::game::engine::Engine;
use crate::input_handler::{MoveInput, parse_move_input};

pub trait GameMode {
    fn get_move(&self, current_turn: Color) -> Option<MoveInput>;
    fn render(
        &self,
        ui: &mut GameDisplay,
        engine: &Engine,
        current_turn: Color,
        last_move: Option<(&ChessMove, &str)>,
    );
    fn frame_delay(&self) -> Option<Duration>;
}

pub struct HumanVsComputer {
    pub human_color: Color,
}

pub struct ComputerVsComputer {
    /// The engine can calculate moves very quickly, so adding a slight delay
    /// between moves makes the game easier to observe.
    pub delay_between_moves: Option<Duration>,
}

pub struct HumanVsHuman;

impl GameMode for HumanVsComputer {
    fn get_move(&self, current_turn: Color) -> Option<MoveInput> {
        if current_turn == self.human_color {
            parse_move_input().ok()
        } else {
            Some(MoveInput::UseEngine)
        }
    }

    fn render(
        &self,
        ui: &mut GameDisplay,
        engine: &Engine,
        current_turn: Color,
        last_move: Option<(&ChessMove, &str)>,
    ) {
        let stats = engine.get_search_stats();
        let stats_display = format!(
            "* Score: {}\n* Positions searched: {} (depth: {})\n* Move took: {}",
            stats.last_score.map_or("-".to_string(), |s| s.to_string()),
            stats.positions_searched,
            stats.depth,
            stats
                .last_search_duration
                .map_or("-".to_string(), |d| format!("{d:?}"))
        );
        let opening_name = engine.get_book_line_name();
        ui.render_game_state(
            engine.board(),
            current_turn,
            last_move,
            Some(&stats_display),
            opening_name.as_deref(),
        );
        if current_turn == self.human_color {
            println!("Enter your move:");
        }
    }

    fn frame_delay(&self) -> Option<Duration> {
        None
    }
}

impl GameMode for ComputerVsComputer {
    fn get_move(&self, _current_turn: Color) -> Option<MoveInput> {
        Some(MoveInput::UseEngine)
    }

    fn render(
        &self,
        ui: &mut GameDisplay,
        engine: &Engine,
        current_turn: Color,
        last_move: Option<(&ChessMove, &str)>,
    ) {
        let stats = engine.get_search_stats();
        let stats_display = format!(
            "* Score: {}\n* Positions searched: {} (depth: {})\n* Move took: {}",
            stats.last_score.map_or("-".to_string(), |s| s.to_string()),
            stats.positions_searched,
            stats.depth,
            stats
                .last_search_duration
                .map_or("-".to_string(), |d| format!("{d:?}"))
        );
        let opening_name = engine.get_book_line_name();
        ui.render_game_state(
            engine.board(),
            current_turn,
            last_move,
            Some(&stats_display),
            opening_name.as_deref(),
        );
    }

    fn frame_delay(&self) -> Option<Duration> {
        self.delay_between_moves
    }
}

impl GameMode for HumanVsHuman {
    fn get_move(&self, _current_turn: Color) -> Option<MoveInput> {
        parse_move_input().ok()
    }

    fn render(
        &self,
        ui: &mut GameDisplay,
        engine: &Engine,
        current_turn: Color,
        last_move: Option<(&ChessMove, &str)>,
    ) {
        let opening_name = engine.get_book_line_name();
        ui.render_game_state(
            engine.board(),
            current_turn,
            last_move,
            None,
            opening_name.as_deref(),
        );
        println!("Enter your move:");
    }

    fn frame_delay(&self) -> Option<Duration> {
        None
    }
}
