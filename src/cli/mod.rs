//! Command-line interface for the chess engine.
//! This module is not part of the public library API.

mod analyze;
mod args;
mod dev;
mod game;
mod uci;

pub(crate) use args::Cli;
