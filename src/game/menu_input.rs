//! Menu input parsing for the end-of-game menu.

use std::str::FromStr;

use crossterm::event::{self, Event, KeyCode, KeyModifiers};

use super::action::GameMode;
use crate::input_handler::InputError;

#[derive(Debug)]
pub enum MenuInput {
    StartOver,
    Exit,
    SwitchGameMode { target: GameMode },
}

impl MenuInput {
    pub fn switch_to_play() -> Self {
        Self::SwitchGameMode {
            target: GameMode::Play,
        }
    }

    pub fn switch_to_watch() -> Self {
        Self::SwitchGameMode {
            target: GameMode::Watch,
        }
    }

    pub fn switch_to_pvp() -> Self {
        Self::SwitchGameMode {
            target: GameMode::Pvp,
        }
    }

    /// Returns the menu command for a key, or `None` if the key is not a menu key.
    pub fn from_key(key: char) -> Option<Self> {
        match key {
            '1' => Some(MenuInput::StartOver),
            'q' => Some(MenuInput::Exit),
            '2' => Some(MenuInput::switch_to_play()),
            '3' => Some(MenuInput::switch_to_watch()),
            '4' => Some(MenuInput::switch_to_pvp()),
            _ => None,
        }
    }
}

impl FromStr for MenuInput {
    type Err = InputError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let trimmed = input.trim().to_lowercase();
        let mut chars = trimmed.chars();

        match (chars.next(), chars.next()) {
            (Some(key), None) => MenuInput::from_key(key),
            _ => None,
        }
        .ok_or_else(|| InputError::InvalidInput {
            input: input.to_string(),
        })
    }
}

/// Parse menu input commands during game end
/// Handles immediate key presses for game control commands
///
/// # Errors
///
/// Returns `InputError::IOError` if a terminal event cannot be read, and `InputError::UserExit` if
/// the user presses Ctrl-C.
pub fn parse_menu_input() -> Result<MenuInput, InputError> {
    loop {
        let ready = event::poll(std::time::Duration::from_millis(100)).map_err(|e| {
            InputError::IOError {
                error: format!("Failed to poll event: {e}"),
            }
        })?;
        if ready
            && let Event::Key(key_event) = event::read().map_err(|e| InputError::IOError {
                error: format!("Failed to read event: {e}"),
            })?
        {
            // Handle Ctrl-C
            if key_event.code == KeyCode::Char('c')
                && key_event.modifiers.contains(KeyModifiers::CONTROL)
            {
                return Err(InputError::UserExit);
            }

            if let KeyCode::Char(key) = key_event.code
                && let Some(menu_input) = MenuInput::from_key(key)
            {
                return Ok(menu_input);
            }
            // Ignore other keys
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_menu_input_parses_each_command() {
        assert!(matches!("1".parse::<MenuInput>(), Ok(MenuInput::StartOver)));
        assert!(matches!("q".parse::<MenuInput>(), Ok(MenuInput::Exit)));
        assert!(matches!(" Q ".parse::<MenuInput>(), Ok(MenuInput::Exit)));

        let expected = [
            ("2", GameMode::Play),
            ("3", GameMode::Watch),
            ("4", GameMode::Pvp),
        ];
        for (input, mode) in expected {
            assert!(
                matches!(
                    input.parse::<MenuInput>(),
                    Ok(MenuInput::SwitchGameMode { target }) if target == mode
                ),
                "{input} should switch to {mode:?}"
            );
        }
    }

    #[test]
    fn test_menu_input_from_key() {
        assert!(matches!(
            MenuInput::from_key('1'),
            Some(MenuInput::StartOver)
        ));
        assert!(matches!(MenuInput::from_key('q'), Some(MenuInput::Exit)));

        let expected = [
            ('2', GameMode::Play),
            ('3', GameMode::Watch),
            ('4', GameMode::Pvp),
        ];
        for (key, mode) in expected {
            assert!(
                matches!(
                    MenuInput::from_key(key),
                    Some(MenuInput::SwitchGameMode { target }) if target == mode
                ),
                "{key} should switch to {mode:?}"
            );
        }
    }

    #[test]
    fn test_menu_input_from_key_ignores_other_keys() {
        for key in ['0', '5', 'Q', 'x', ' ', '\n'] {
            assert!(
                MenuInput::from_key(key).is_none(),
                "{key:?} should not be a menu key"
            );
        }
    }

    #[test]
    fn test_menu_input_rejects_unknown_command() {
        let result = "5".parse::<MenuInput>();
        assert!(matches!(result, Err(InputError::InvalidInput { .. })));
    }
}
