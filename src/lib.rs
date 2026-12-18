//! A classical chess engine.
//!
//! The engine has three layers:
//! - `alpha_beta_searcher`: a game-agnostic alpha-beta search.
//! - `chess_search`: the chess implementation of the search traits.
//! - `board`, `chess_move`, `move_generator`, and `evaluate`: the chess rules and evaluation.
//!
//! The `game`, `tui`, `uci`, `web`, and `tools` modules use the engine. The `chess` binary runs
//! them.

pub mod alpha_beta_searcher;
pub mod board;
pub mod book;
pub mod chess_move;
pub mod chess_search;
pub mod diagnostics;
pub mod evaluate;
pub mod game;
pub mod input_handler;
pub mod move_generator;
pub mod prelude;
pub mod tools;
pub mod tui;
pub mod tunable;
pub mod uci;
pub mod web;
