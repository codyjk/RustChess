//! Interactive game commands: play, watch, and pvp.

use anyhow::{Context, Result};
use chess::board::Board;
use chess::board::color::Color;
use chess::board::fen::STARTING_POSITION_FEN;
use chess::game::action::GameMode;
use chess::game::session::run_session;

/// Search depth of the computer when the player does not set `--depth`.
const DEFAULT_GAME_DEPTH: u8 = 6;

// Options for games where the computer plays.
#[derive(clap::Args)]
struct GameArgs {
    /// Search depth of the computer, in plies.
    #[arg(
        short,
        long,
        default_value_t = DEFAULT_GAME_DEPTH,
        value_parser = clap::value_parser!(u8).range(1..)
    )]
    depth: u8,
    /// Start position, in FEN notation.
    #[arg(long = "fen", value_name = "FEN", default_value = STARTING_POSITION_FEN)]
    starting_position: Board,
}

// Options for `play`.
#[derive(clap::Args)]
pub(crate) struct PlayArgs {
    #[command(flatten)]
    game: GameArgs,
    /// Your color: white, black, or random.
    #[arg(short, long, default_value = "random")]
    color: Color,
}

impl PlayArgs {
    pub(crate) fn run(self) -> Result<()> {
        start(
            GameMode::Play,
            self.game.depth,
            self.color,
            self.game.starting_position,
        )
    }
}

// Options for `watch`.
#[derive(clap::Args)]
pub(crate) struct WatchArgs {
    #[command(flatten)]
    game: GameArgs,
}

impl WatchArgs {
    pub(crate) fn run(self) -> Result<()> {
        // The human color applies only if the player switches to `play` after a game.
        start(
            GameMode::Watch,
            self.game.depth,
            Color::White,
            self.game.starting_position,
        )
    }
}

// Options for `pvp`.
#[derive(clap::Args)]
pub(crate) struct PvpArgs {
    /// Start position, in FEN notation.
    #[arg(long = "fen", value_name = "FEN", default_value = STARTING_POSITION_FEN)]
    starting_position: Board,
}

impl PvpArgs {
    pub(crate) fn run(self) -> Result<()> {
        // The depth and the human color apply only if the player switches to `play` or
        // `watch` after a game.
        start(
            GameMode::Pvp,
            DEFAULT_GAME_DEPTH,
            Color::White,
            self.starting_position,
        )
    }
}

fn start(mode: GameMode, depth: u8, human_color: Color, starting_position: Board) -> Result<()> {
    run_session(mode, depth, human_color, starting_position)
        .context("failed to start the terminal UI")
}
