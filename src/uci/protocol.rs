//! UCI protocol state machine and command execution

use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::ops::RangeInclusive;
use std::str::FromStr;

use common::bitboard::Square;

use super::command_parser::UciCommand;
use super::response_formatter::UciResponseFormatter;
use crate::alpha_beta_searcher::DEFAULT_TT_SIZE_MB;
use crate::board::Board;
use crate::board::color::Color;
use crate::board::piece::Piece;
use crate::game::engine::{Engine, EngineConfig};
use crate::tunable;

/// Current state of the UCI protocol
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum UciState {
    /// Waiting for 'uci' command to initialize
    WaitingForUci,
    /// Ready to receive commands
    Ready,
    /// Currently searching
    Searching,
}

/// Smallest and largest values of the `Hash` option, in megabytes.
const HASH_RANGE_MB: RangeInclusive<usize> = 1..=4096;

/// Largest value of the `Threads` option.
const MAX_THREADS: usize = 256;

/// Default value of the `Threads` option. A new engine searches the root moves in the global
/// Rayon pool, which has one thread for each CPU.
fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, NonZeroUsize::get)
}

/// Returns the `option` lines of the `uci` response.
fn option_lines() -> Vec<String> {
    #[cfg_attr(not(feature = "tune"), allow(unused_mut))]
    let mut lines = vec![
        UciResponseFormatter::format_spin_option(
            "Hash",
            DEFAULT_TT_SIZE_MB,
            *HASH_RANGE_MB.start(),
            *HASH_RANGE_MB.end(),
        ),
        UciResponseFormatter::format_spin_option("Threads", default_threads(), 1, MAX_THREADS),
        UciResponseFormatter::format_check_option("OwnBook", true),
    ];
    // With the `tune` feature, a tuner can set each search constant.
    #[cfg(feature = "tune")]
    lines.extend(tunable::TUNABLES.iter().map(|&(name, default, min, max)| {
        UciResponseFormatter::format_spin_option(name, default, min, max)
    }));
    lines
}

/// Parses the value of a spin option, and checks that it is in `range`.
fn parse_spin(
    name: &str,
    value: Option<&str>,
    range: RangeInclusive<usize>,
) -> Result<usize, String> {
    let value = value.ok_or_else(|| format!("option {name} requires a value"))?;
    let number: usize = value
        .parse()
        .map_err(|_| format!("invalid {name} value: {value}"))?;
    if range.contains(&number) {
        Ok(number)
    } else {
        Err(format!(
            "{name} must be from {} to {}, not {number}",
            range.start(),
            range.end()
        ))
    }
}

/// Converts a score that is positive when White is better to the UCI form, which is positive
/// when the side to move is better.
fn side_to_move_score(white_score: i16, turn: Color) -> i16 {
    if turn.maximize_score() {
        white_score
    } else {
        white_score.saturating_neg()
    }
}

/// Calculate time allocation for a single move.
///
/// Uses `time_remaining / time_divisor + increment * time_increment_percent / 100` (30 and 80 by
/// default), clamped to not exceed `time_remaining - 50ms` safety margin.
fn allocate_time(time_remaining_ms: u64, increment_ms: u64) -> u64 {
    let base = time_remaining_ms / tunable::time_divisor() as u64;
    let inc_bonus = increment_ms * tunable::time_increment_percent() as u64 / 100;
    let budget = base + inc_bonus;
    let safety_margin = 50;
    let max_allowed = time_remaining_ms.saturating_sub(safety_margin);
    budget.min(max_allowed).max(1) // always at least 1ms
}

/// UCI protocol handler
pub struct UciProtocol {
    state: UciState,
    engine: Engine,
    should_quit: bool,
}

impl Default for UciProtocol {
    fn default() -> Self {
        Self::new()
    }
}

impl UciProtocol {
    /// Create a new UCI protocol handler
    pub fn new() -> Self {
        Self {
            state: UciState::WaitingForUci,
            engine: Engine::with_config(EngineConfig::default()),
            should_quit: false,
        }
    }

    /// Check if the protocol should quit
    pub fn should_quit(&self) -> bool {
        self.should_quit
    }

    /// Execute a UCI command and return the response
    pub fn execute_command(&mut self, command: UciCommand) -> Option<String> {
        match command {
            UciCommand::Uci => {
                self.state = UciState::Ready;
                Some(UciResponseFormatter::format_uci_response(&option_lines()))
            }

            UciCommand::IsReady => Some(UciResponseFormatter::format_ready_response()),

            UciCommand::UciNewGame => {
                self.engine.new_game();
                None
            }

            UciCommand::Position { fen, moves } => {
                if let Err(e) = self.set_position(fen, moves) {
                    Some(UciResponseFormatter::format_error(&e))
                } else {
                    None
                }
            }

            UciCommand::Go {
                depth,
                movetime,
                wtime,
                btime,
                winc,
                binc,
                infinite,
            } => {
                self.state = UciState::Searching;

                // Determine time budget and depth
                let time_budget_ms = if let Some(mt) = movetime {
                    // movetime takes precedence
                    Some(mt)
                } else if !infinite {
                    // Calculate time budget from clock
                    let turn = self.engine.board().turn();
                    let (time_for_side, increment) = match turn {
                        Color::White => (wtime.unwrap_or(0), winc.unwrap_or(0)),
                        Color::Black => (btime.unwrap_or(0), binc.unwrap_or(0)),
                    };
                    if time_for_side > 0 {
                        Some(allocate_time(time_for_side, increment))
                    } else {
                        None
                    }
                } else {
                    None // infinite
                };

                // Reset depth to default before each search -- depth is per-command,
                // not persistent across go commands.
                const DEFAULT_DEPTH: u8 = 4;
                self.engine.set_search_depth(depth.unwrap_or(DEFAULT_DEPTH));

                let nodes_before = self.engine.get_search_stats().positions_searched;
                let result = if let Some(budget_ms) = time_budget_ms {
                    let budget = std::time::Duration::from_millis(budget_ms);
                    self.engine.get_best_move_with_time_limit(budget)
                } else {
                    self.engine.get_best_move()
                };

                self.state = UciState::Ready;

                match result {
                    Ok(best_move) => {
                        let uci_move = best_move.to_uci();
                        let bestmove = UciResponseFormatter::format_bestmove_response(&uci_move);
                        let info = self.search_info(nodes_before, &uci_move);
                        Some(format!("{info}\n{bestmove}"))
                    }
                    // A GUI waits for `bestmove` after `go`. Without it, the engine loses on time.
                    // `0000` is the UCI null move: the engine has no move to play.
                    Err(e) => Some(format!(
                        "{}\n{}",
                        UciResponseFormatter::format_error(&format!("{e:?}")),
                        UciResponseFormatter::format_bestmove_response("0000")
                    )),
                }
            }

            UciCommand::Stop => {
                // For now, we don't support stopping mid-search
                // Since our search is synchronous
                self.state = UciState::Ready;
                None
            }

            UciCommand::Quit => {
                self.should_quit = true;
                None
            }

            UciCommand::SetOption { name, value } => self
                .set_option(&name, value.as_deref())
                .err()
                .map(|e| UciResponseFormatter::format_error(&e)),

            UciCommand::Unknown(cmd) => {
                if !cmd.is_empty() {
                    Some(UciResponseFormatter::format_error(&format!(
                        "Unknown command: {cmd}"
                    )))
                } else {
                    None
                }
            }
        }
    }

    /// Set the board position from FEN or startpos, optionally applying moves
    fn set_position(&mut self, fen: Option<String>, moves: Vec<String>) -> Result<(), String> {
        // Create board from FEN or use starting position
        let board = if let Some(fen_string) = fen {
            Board::from_str(&fen_string).map_err(|e| format!("Invalid FEN: {e:?}"))?
        } else {
            Board::default()
        };

        // Keep the engine, so that the transposition table and the options stay.
        self.engine.set_position(board);

        // Apply moves if any
        for move_str in moves {
            self.apply_uci_move(&move_str)?;
        }

        Ok(())
    }

    /// Returns the `info` lines of the last search. `nodes_before` is the node count before the
    /// search. If the node count did not change, the move came from the book. A book move gets
    /// an `info` line at depth 0 with the static evaluation as its score, because match runners
    /// such as fastchess expect an `info` line with a score before each `bestmove`.
    fn search_info(&mut self, nodes_before: usize, best_move: &str) -> String {
        let stats = self.engine.get_search_stats();
        let nodes = stats.positions_searched.saturating_sub(nodes_before);
        let turn = self.engine.board().turn();
        if nodes == 0 {
            let static_score = self.engine.get_score(turn);
            let score_cp = Some(side_to_move_score(static_score, turn));
            let note = UciResponseFormatter::format_info_string("book move");
            let info = UciResponseFormatter::format_info(0, 0, 0, score_cp, Some(best_move));
            return format!("{note}\n{info}");
        }
        let depth = stats.completed_depth.unwrap_or(0);
        let score_cp = stats
            .last_score
            .map(|score| side_to_move_score(score, turn));
        let time_ms = stats
            .last_search_duration
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        UciResponseFormatter::format_info(depth, nodes, time_ms, score_cp, Some(best_move))
    }

    /// Sets an engine option. Option names are not case-sensitive.
    fn set_option(&mut self, name: &str, value: Option<&str>) -> Result<(), String> {
        match name.to_lowercase().as_str() {
            "hash" => {
                let size_mb = parse_spin(name, value, HASH_RANGE_MB)?;
                self.engine.set_hash_mb(size_mb);
            }
            "threads" => {
                let threads = parse_spin(name, value, 1..=MAX_THREADS)?;
                self.engine
                    .set_threads(threads)
                    .map_err(|e| e.to_string())?;
            }
            "ownbook" => match value.map(str::to_lowercase).as_deref() {
                Some("true") => self.engine.set_use_book(true),
                Some("false") => self.engine.set_use_book(false),
                _ => return Err(format!("OwnBook must be true or false, not {value:?}")),
            },
            #[cfg(feature = "tune")]
            _ if tunable::TUNABLES
                .iter()
                .any(|(tunable, ..)| tunable.eq_ignore_ascii_case(name)) =>
            {
                let value: i32 = value
                    .and_then(|v| v.trim().parse().ok())
                    .ok_or_else(|| format!("{name} needs an integer value, not {value:?}"))?;
                tunable::set_tunable(name, value);
            }
            _ => return Err(format!("Unknown option: {name}")),
        }
        Ok(())
    }

    /// Apply a single UCI move to the engine
    fn apply_uci_move(&mut self, uci_move: &str) -> Result<(), String> {
        // UCI moves are in format "e2e4" or "e7e8q" (with promotion)
        if uci_move.len() < 4 || uci_move.len() > 5 {
            return Err(format!("Invalid UCI move format: {uci_move}"));
        }

        let from_square = Square::from_algebraic(&uci_move[0..2])
            .ok_or_else(|| format!("Invalid from square: {}", &uci_move[0..2]))?;
        let to_square = Square::from_algebraic(&uci_move[2..4])
            .ok_or_else(|| format!("Invalid to square: {}", &uci_move[2..4]))?;

        let promotion = uci_move.chars().nth(4).map(|c| match c {
            'r' => Piece::Rook,
            'b' => Piece::Bishop,
            'n' => Piece::Knight,
            // 'q' and any unknown character promote to a queen.
            _ => Piece::Queen,
        });

        self.engine
            .make_move_by_squares_with_promotion(from_square, to_square, promotion)
            .map_err(|e| format!("Invalid move: {e:?}"))?;

        // Toggle turn after successful move
        self.engine.board_mut().toggle_turn();
        self.engine.record_position_hash();

        Ok(())
    }

    /// Run the UCI protocol loop, reading from stdin and writing to stdout
    pub fn run(&mut self) {
        let stdin = io::stdin();
        let mut stdout = io::stdout();

        loop {
            // Read command from stdin
            let mut input = String::new();
            if stdin.read_line(&mut input).is_err() {
                break;
            }

            // Parse command
            let command = match input.parse::<UciCommand>() {
                Ok(cmd) => cmd,
                Err(e) => {
                    let error_response = UciResponseFormatter::format_error(&e);
                    writeln!(stdout, "{error_response}").ok();
                    stdout.flush().ok();
                    continue;
                }
            };

            // Execute command
            if let Some(response) = self.execute_command(command) {
                writeln!(stdout, "{response}").ok();
                stdout.flush().ok();
            }

            // Check if we should quit
            if self.should_quit() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_initial_state() {
        let protocol = UciProtocol::new();
        assert_eq!(protocol.state, UciState::WaitingForUci);
        assert!(!protocol.should_quit());
    }

    #[test]
    fn test_uci_command() {
        let mut protocol = UciProtocol::new();
        let response = protocol.execute_command(UciCommand::Uci);
        assert!(response.is_some());
        assert_eq!(protocol.state, UciState::Ready);
    }

    #[test]
    fn test_isready_command() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        let response = protocol.execute_command(UciCommand::IsReady);
        assert_eq!(response, Some("readyok".to_string()));
    }

    #[test]
    fn test_quit_command() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Quit);
        assert!(protocol.should_quit());
    }

    #[test]
    fn test_position_startpos() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        let result = protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec![],
        });
        assert!(result.is_none()); // No response expected for position command
    }

    #[test]
    fn test_position_with_moves() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        let result = protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec!["e2e4".to_string(), "e7e5".to_string()],
        });
        assert!(result.is_none()); // No error expected
    }

    /// Checks that the last line of a `go` response is a `bestmove` line. A searched move has an
    /// `info` line before it.
    fn has_bestmove(response: &str) -> bool {
        response
            .lines()
            .last()
            .is_some_and(|line| line.starts_with("bestmove "))
    }

    fn go_cmd(
        depth: Option<u8>,
        movetime: Option<u64>,
        wtime: Option<u64>,
        btime: Option<u64>,
        winc: Option<u64>,
        binc: Option<u64>,
        infinite: bool,
    ) -> UciCommand {
        UciCommand::Go {
            depth,
            movetime,
            wtime,
            btime,
            winc,
            binc,
            infinite,
        }
    }

    #[test]
    fn test_go_command() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec![],
        });

        let response =
            protocol.execute_command(go_cmd(Some(4), None, None, None, None, None, false));
        assert!(response.is_some());
        let response_str = response.unwrap();
        assert!(has_bestmove(&response_str));
    }

    #[test]
    fn test_go_movetime_uses_time_limit() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec![],
        });

        let start = std::time::Instant::now();
        let response =
            protocol.execute_command(go_cmd(None, Some(500), None, None, None, None, false));
        let elapsed = start.elapsed();

        assert!(response.is_some());
        assert!(has_bestmove(&response.unwrap()));
        assert!(
            elapsed < std::time::Duration::from_secs(2),
            "movetime 500ms should finish well under 2s, took {elapsed:?}"
        );
    }

    #[test]
    fn test_go_wtime_btime_uses_time_budget() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec![],
        });

        let response = protocol.execute_command(go_cmd(
            None,
            None,
            Some(60000),
            Some(60000),
            None,
            None,
            false,
        ));
        assert!(response.is_some());
        assert!(has_bestmove(&response.unwrap()));
    }

    #[test]
    fn test_go_wtime_btime_with_increment() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec![],
        });

        let response = protocol.execute_command(go_cmd(
            None,
            None,
            Some(10000),
            Some(10000),
            Some(1000),
            Some(1000),
            false,
        ));
        assert!(response.is_some());
        assert!(has_bestmove(&response.unwrap()));
    }

    #[test]
    fn test_go_depth_override_works() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec![],
        });

        // Depth 1 should be very fast
        let start = std::time::Instant::now();
        let response =
            protocol.execute_command(go_cmd(Some(1), None, None, None, None, None, false));
        let elapsed_d1 = start.elapsed();

        assert!(response.is_some());
        assert!(has_bestmove(&response.unwrap()));
        assert!(
            elapsed_d1 < std::time::Duration::from_millis(500),
            "Depth 1 should be very fast, took {elapsed_d1:?}"
        );
    }

    #[test]
    fn test_time_allocation_formula() {
        // Standard game: 60s remaining, no increment
        let budget = allocate_time(60000, 0);
        assert_eq!(budget, 2000, "60s / 30 = 2s");

        // With increment: 10s remaining, 1s increment
        let budget = allocate_time(10000, 1000);
        assert_eq!(budget, 10000 / 30 + 800, "10s/30 + 1s*0.8");

        // Very low time: 100ms, no increment
        let budget = allocate_time(100, 0);
        assert!(
            budget <= 50,
            "100ms should budget at most 50ms (safety margin)"
        );
        assert!(budget >= 1, "Always at least 1ms");

        // Zero time remaining
        let budget = allocate_time(0, 0);
        assert_eq!(budget, 1, "Zero time should still give 1ms minimum");
    }

    #[test]
    fn test_position_fen_then_go() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1".to_string()),
            moves: vec![],
        });

        let response =
            protocol.execute_command(go_cmd(Some(2), None, None, None, None, None, false));
        assert!(response.is_some());
        assert!(has_bestmove(&response.unwrap()));
    }

    #[test]
    fn test_position_with_moves_then_go() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec!["e2e4".to_string(), "e7e5".to_string()],
        });

        let response =
            protocol.execute_command(go_cmd(Some(2), None, None, None, None, None, false));
        assert!(response.is_some());
        assert!(has_bestmove(&response.unwrap()));
    }

    #[test]
    fn test_go_depth_does_not_persist() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec![],
        });

        // First search at depth 1
        protocol.execute_command(go_cmd(Some(1), None, None, None, None, None, false));

        // Second search without explicit depth should use default (4), not 1.
        // Verify via the engine's configured search depth after Go resets it.
        let response = protocol.execute_command(go_cmd(None, None, None, None, None, None, false));
        assert!(response.is_some());
        assert!(has_bestmove(&response.unwrap()));
        // After Go with no depth, engine should be at default depth (4), not 1
        assert_eq!(
            protocol.engine.search_depth(),
            4,
            "Search depth should reset to default (4) after go without explicit depth"
        );
    }

    fn set_option(protocol: &mut UciProtocol, name: &str, value: &str) -> Option<String> {
        protocol.execute_command(UciCommand::SetOption {
            name: name.to_string(),
            value: Some(value.to_string()),
        })
    }

    fn startpos() -> UciCommand {
        UciCommand::Position {
            fen: None,
            moves: vec![],
        }
    }

    fn position(fen: &str, moves: &[&str]) -> UciCommand {
        UciCommand::Position {
            fen: Some(fen.to_string()),
            moves: moves.iter().map(|m| (*m).to_string()).collect(),
        }
    }

    #[test]
    fn test_plays_en_passant_capture_of_checking_pawn() {
        // From an engine match: f2f4 gives check, and g4f3 (en passant) is the only legal move.
        // The engine found no move, printed no bestmove, and lost on time.
        let mut protocol = UciProtocol::new();
        set_option(&mut protocol, "OwnBook", "false");
        protocol.execute_command(position("5Q2/3R4/8/3Bk3/1p3Pp1/2P5/8/2K5 b - f3 0 46", &[]));
        let response = protocol
            .execute_command(go_cmd(
                None,
                None,
                Some(3502),
                Some(3940),
                Some(80),
                Some(80),
                false,
            ))
            .unwrap();
        assert_eq!(response.lines().last(), Some("bestmove g4f3"), "{response}");
    }

    #[test]
    fn test_position_accepts_en_passant_evasion_in_move_list() {
        let mut protocol = UciProtocol::new();
        let response = protocol.execute_command(position(
            "5Q2/3R4/8/3Bk3/1p3Pp1/2P5/8/2K5 b - f3 0 46",
            &["g4f3"],
        ));
        assert!(response.is_none(), "{response:?}");
        assert_eq!(
            protocol.engine.board().to_fen(),
            "5Q2/3R4/8/3Bk3/1p6/2P2p2/8/2K5 w - - 0 47"
        );
    }

    #[test]
    fn test_go_without_legal_moves_prints_null_bestmove() {
        // Black is checkmated. A GUI does not send go here, but if it does, it must get a
        // bestmove, or it waits until the clock runs out.
        let mut protocol = UciProtocol::new();
        set_option(&mut protocol, "OwnBook", "false");
        protocol.execute_command(position("R5k1/5ppp/8/8/8/8/8/6K1 b - - 0 1", &[]));
        let response = protocol
            .execute_command(go_cmd(Some(2), None, None, None, None, None, false))
            .unwrap();
        assert_eq!(response.lines().last(), Some("bestmove 0000"), "{response}");
    }

    #[test]
    fn test_uci_lists_options() {
        let mut protocol = UciProtocol::new();
        let response = protocol.execute_command(UciCommand::Uci).unwrap();
        assert!(response.contains("option name Hash type spin default 64 min 1 max 4096"));
        assert!(response.contains("option name Threads type spin default "));
        assert!(response.contains("option name OwnBook type check default true"));
        assert!(response.ends_with("uciok"));
    }

    #[test]
    fn test_own_book_false_searches_and_stays_after_position() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        assert_eq!(set_option(&mut protocol, "OwnBook", "false"), None);
        // The position command must not reset the option.
        protocol.execute_command(startpos());
        let response =
            protocol.execute_command(go_cmd(Some(2), None, None, None, None, None, false));
        assert!(has_bestmove(&response.unwrap()));
        assert!(
            protocol.engine.get_search_stats().positions_searched > 0,
            "the engine should search, not play a book move"
        );
    }

    #[test]
    fn test_search_prints_info_line_before_bestmove() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        set_option(&mut protocol, "OwnBook", "false");
        protocol.execute_command(startpos());
        let response = protocol
            .execute_command(go_cmd(Some(3), None, None, None, None, None, false))
            .unwrap();
        let lines: Vec<&str> = response.lines().collect();
        assert_eq!(lines.len(), 2, "{response}");
        assert!(lines[0].starts_with("info depth 3 nodes "), "{response}");
        assert!(lines[0].contains(" score cp "), "{response}");
        let best_move = lines[1].strip_prefix("bestmove ").unwrap();
        assert!(
            lines[0].ends_with(&format!(" pv {best_move}")),
            "{response}"
        );
    }

    #[test]
    fn test_info_score_is_from_side_to_move() {
        // Black to move, and Black is a queen up. The score must be positive for Black.
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        set_option(&mut protocol, "OwnBook", "false");
        protocol.execute_command(UciCommand::Position {
            fen: Some("4k3/8/8/3q4/8/8/8/4K3 b - - 0 1".to_string()),
            moves: vec![],
        });
        let response = protocol
            .execute_command(go_cmd(Some(3), None, None, None, None, None, false))
            .unwrap();
        let cp: i32 = response
            .split_whitespace()
            .skip_while(|word| *word != "cp")
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        assert!(cp > 500, "{response}");
    }

    #[test]
    fn test_own_book_true_plays_book_move_at_start() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(startpos());
        let response = protocol
            .execute_command(go_cmd(Some(2), None, None, None, None, None, false))
            .unwrap();
        let lines: Vec<&str> = response.lines().collect();
        assert_eq!(lines.len(), 3, "{response}");
        assert_eq!(lines[0], "info string book move");
        let best_move = lines[2].strip_prefix("bestmove ").unwrap();
        assert!(
            lines[1].starts_with("info depth 0 nodes 0 time 0 score cp "),
            "{response}"
        );
        assert!(
            lines[1].ends_with(&format!(" pv {best_move}")),
            "{response}"
        );
        assert_eq!(protocol.engine.get_search_stats().positions_searched, 0);
    }

    #[test]
    fn test_setoption_names_are_not_case_sensitive() {
        let mut protocol = UciProtocol::new();
        assert_eq!(set_option(&mut protocol, "ownbook", "FALSE"), None);
        assert_eq!(set_option(&mut protocol, "HASH", "1"), None);
        assert_eq!(set_option(&mut protocol, "threads", "1"), None);
    }

    #[test]
    fn test_search_with_each_thread_count() {
        for threads in ["1", "2"] {
            let mut protocol = UciProtocol::new();
            protocol.execute_command(UciCommand::Uci);
            assert_eq!(set_option(&mut protocol, "Threads", threads), None);
            assert_eq!(set_option(&mut protocol, "Hash", "1"), None);
            assert_eq!(set_option(&mut protocol, "OwnBook", "false"), None);
            protocol.execute_command(startpos());
            let response =
                protocol.execute_command(go_cmd(Some(3), None, None, None, None, None, false));
            assert!(has_bestmove(&response.unwrap()));
        }
    }

    #[test]
    fn test_setoption_rejects_bad_values() {
        let mut protocol = UciProtocol::new();
        for (name, value) in [
            ("Hash", "0"),
            ("Hash", "4097"),
            ("Hash", "big"),
            ("Threads", "0"),
            ("Threads", "257"),
            ("OwnBook", "yes"),
            ("NoSuchOption", "10"),
        ] {
            let response = set_option(&mut protocol, name, value);
            assert!(
                response.is_some_and(|r| r.starts_with("info string Error: ")),
                "setoption {name} {value} should fail"
            );
        }
        let response = protocol.execute_command(UciCommand::SetOption {
            name: "Hash".to_string(),
            value: None,
        });
        assert!(response.is_some_and(|r| r.contains("requires a value")));
    }

    #[test]
    fn test_ucinewgame_resets_position() {
        let mut protocol = UciProtocol::new();
        protocol.execute_command(UciCommand::Uci);
        protocol.execute_command(UciCommand::Position {
            fen: None,
            moves: vec!["e2e4".to_string()],
        });
        assert_eq!(protocol.execute_command(UciCommand::UciNewGame), None);
        assert_eq!(
            protocol.engine.board().current_position_hash(),
            Board::default().current_position_hash()
        );
    }
}
