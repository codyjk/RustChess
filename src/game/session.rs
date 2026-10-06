//! Game session: runs games in one mode and switches modes when the player asks.

use std::io;

use crate::board::Board;
use crate::board::color::Color;
use crate::game::action::{GameAction, GameMode};
use crate::game::engine::EngineConfig;
use crate::game::input_source::{ConditionalInput, EngineInput, HumanInput, InputSource};
use crate::game::r#loop::GameLoop;
use crate::game::renderer::{GameRenderer, TuiRenderer};

/// Search depth for player-versus-player games. The engine does not search in these games.
const PVP_SEARCH_DEPTH: u8 = 0;

/// Runs games until the player exits.
///
/// Each game starts from `starting_position`. After a game ends, the player can restart it,
/// switch to another mode, or exit.
///
/// # Errors
///
/// Returns an error if the terminal UI cannot start.
pub fn run_session(
    initial_mode: GameMode,
    depth: u8,
    human_color: Color,
    starting_position: Board,
) -> io::Result<()> {
    let mut mode = initial_mode;
    loop {
        let position = starting_position.clone();
        let action = match mode {
            GameMode::Play => run_game(
                ConditionalInput { human_color },
                TuiRenderer::new(Some(human_color))?,
                config(depth, position),
            ),
            GameMode::Watch => run_game(
                EngineInput,
                TuiRenderer::new(None)?,
                config(depth, position),
            ),
            GameMode::Pvp => run_game(
                HumanInput,
                TuiRenderer::new(None)?,
                config(PVP_SEARCH_DEPTH, position),
            ),
        };

        match action {
            GameAction::RestartSameMode => {}
            GameAction::SwitchGameMode { target } => mode = target,
            GameAction::Exit => return Ok(()),
        }
    }
}

fn run_game<I, R>(input_source: I, renderer: R, config: EngineConfig) -> GameAction
where
    I: InputSource,
    R: GameRenderer,
{
    GameLoop::new(input_source, renderer, config).run()
}

fn config(search_depth: u8, starting_position: Board) -> EngineConfig {
    EngineConfig {
        search_depth,
        starting_position,
    }
}
