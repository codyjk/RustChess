//! Move input parsing and validation.

use std::str::FromStr;
use std::sync::LazyLock;

use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use regex::Regex;
use thiserror::Error;

static COORD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("^([a-h][1-8])([a-h][1-8])$").expect("COORD_RE regex should be valid")
});
static ALG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("^([NBRQK]?[a-h]?[1-8]?x?[a-h][1-8](=[NBRQ])?[+#]?|O-O(-O)?)$")
        .expect("ALG_RE regex should be valid")
});

#[derive(Error, Debug)]
pub enum InputError {
    #[error("io error: {error:?}")]
    IOError { error: String },
    #[error("invalid input: {input:?}")]
    InvalidInput { input: String },
    #[error("user requested exit (Ctrl-C)")]
    UserExit,
}

#[derive(Debug)]
pub enum MoveInput {
    Coordinate { from: String, to: String },
    Algebraic { notation: String },
    UseEngine,
}

impl FromStr for MoveInput {
    type Err = InputError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        if let Some(caps) = COORD_RE.captures(input) {
            return Ok(MoveInput::Coordinate {
                from: caps[1].to_string(),
                to: caps[2].to_string(),
            });
        }

        if let Some(caps) = ALG_RE.captures(input) {
            return Ok(MoveInput::Algebraic {
                notation: caps[1].to_string(),
            });
        }

        Err(InputError::InvalidInput {
            input: input.to_string(),
        })
    }
}

/// Parse chess move input (coordinates, algebraic notation, or "use engine")
/// Used during gameplay when entering moves
///
/// # Errors
///
/// Returns `InputError::IOError` if a terminal event cannot be read or stdout cannot be flushed.
/// Returns `InputError::UserExit` if the user presses Ctrl-C, and `InputError::InvalidInput` if the
/// text is not a valid move format.
pub fn parse_move_input() -> Result<MoveInput, InputError> {
    use std::io::Write;

    let mut input = String::new();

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

            match key_event.code {
                KeyCode::Enter => {
                    if !input.is_empty() {
                        println!(); // Move to next line after input
                        break;
                    }
                }
                KeyCode::Char(c) => {
                    input.push(c);
                    print!("{c}"); // Echo the character
                    std::io::stdout().flush().map_err(|e| InputError::IOError {
                        error: format!("Failed to flush stdout: {e}"),
                    })?;
                }
                KeyCode::Backspace if !input.is_empty() => {
                    input.pop();
                    print!("\x08 \x08"); // Erase character: backspace, space, backspace
                    std::io::stdout().flush().map_err(|e| InputError::IOError {
                        error: format!("Failed to flush stdout: {e}"),
                    })?;
                }
                _ => {}
            }
        }
    }

    input.trim().parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_move_input_parses_coordinates() {
        let input: MoveInput = "e2e4".parse().unwrap();
        assert!(matches!(
            input,
            MoveInput::Coordinate { ref from, ref to } if from == "e2" && to == "e4"
        ));
    }

    #[test]
    fn test_move_input_parses_algebraic_notation() {
        for notation in [
            "e4", "Nf3", "exd5", "Qxh7#", "e8=Q+", "O-O", "O-O-O", "Rae1",
        ] {
            let input: MoveInput = notation.parse().unwrap();
            assert!(
                matches!(input, MoveInput::Algebraic { notation: ref n } if n == notation),
                "{notation} should parse as algebraic notation"
            );
        }
    }

    #[test]
    fn test_move_input_rejects_invalid_input() {
        for invalid in ["", "e9", "i2i4", "hello", "e2-e4"] {
            let result = invalid.parse::<MoveInput>();
            assert!(
                matches!(result, Err(InputError::InvalidInput { .. })),
                "{invalid:?} should be rejected"
            );
        }
    }
}
