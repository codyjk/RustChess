//! Game loop and engine coordination.

pub mod action;
pub mod alpha_beta_benchmark;
pub mod display;
pub mod engine;
pub mod input_source;
pub mod r#loop; // `loop` is reserved keyword, need to escape with `r#`
pub mod menu_input;
pub mod mode;
pub mod position_counter;
pub mod puzzle_suite;
pub mod renderer;
pub mod stockfish_elo;
mod stockfish_interface;
