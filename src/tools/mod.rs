//! Developer tools: perft, search benchmarks, Stockfish Elo estimate, puzzle suite, and Texel
//! tuning.
//!
//! The `chess dev` subcommands run these tools.

pub mod alpha_beta_benchmark;
pub mod bench;
pub mod position_counter;
pub mod puzzle_suite;
pub mod stockfish_elo;
mod stockfish_interface;
pub mod texel;
