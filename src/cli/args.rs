//! Top-level command-line arguments and command dispatch.

use anyhow::Result;
use clap::{Parser, Subcommand};

use super::analyze::BestMoveArgs;
use super::dev::{DevCommand, EloArgs, PerftArgs, PuzzlesArgs, SearchBenchArgs};
use super::game::{PlayArgs, PvpArgs, WatchArgs};
use super::uci::UciArgs;
use super::web::WebArgs;

/// A classical chess engine implemented in Rust ♛
#[derive(Parser)]
#[command(name = "chess", version)]
pub(crate) struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Play a game against the computer.
    ///
    /// The computer searches for the best move with alpha-beta pruning at the given depth.
    Play(PlayArgs),
    /// Watch the computer play against itself.
    Watch(WatchArgs),
    /// Play a game against another human on this computer.
    Pvp(PvpArgs),
    /// Play the computer in a web browser.
    ///
    /// Starts a local web server and opens the page in your browser. The game stays on the
    /// server, so you can reload the page.
    Web(WebArgs),
    /// Print the best move for a position, in algebraic notation.
    #[command(alias = "calculate-best-move")]
    BestMove(BestMoveArgs),
    /// Start UCI (Universal Chess Interface) mode for chess GUIs.
    ///
    /// UCI mode reads commands from stdin and writes responses to stdout. Use it with
    /// GUIs such as Arena, cutechess-cli, or lichess.
    Uci(UciArgs),
    /// Developer tools: perft, search benchmark, Elo estimate, and puzzles.
    #[command(subcommand)]
    Dev(DevCommand),

    // Old command names of the `dev` commands. The help does not show them, but scripts can
    // still use them. (`calculate-best-move` is an alias of `best-move`.)
    /// Old name of `dev perft`.
    #[command(name = "count-positions", hide = true)]
    CountPositions(PerftArgs),
    /// Old name of `dev search-bench`.
    #[command(name = "benchmark-alpha-beta", hide = true)]
    BenchmarkAlphaBeta(SearchBenchArgs),
    /// Old name of `dev elo`.
    #[command(name = "determine-stockfish-elo", hide = true)]
    DetermineStockfishElo(EloArgs),
    /// Old name of `dev puzzles`.
    #[command(name = "solve-puzzles", hide = true)]
    SolvePuzzles(PuzzlesArgs),
}

impl Cli {
    /// Runs the selected command.
    pub(crate) fn run(self) -> Result<()> {
        match self.command {
            Command::Play(args) => args.run(),
            Command::Watch(args) => args.run(),
            Command::Pvp(args) => args.run(),
            Command::Web(args) => args.run(),
            Command::BestMove(args) => args.run(),
            Command::Uci(args) => args.run(),
            Command::Dev(command) => command.run(),
            Command::CountPositions(args) => args.run(),
            Command::BenchmarkAlphaBeta(args) => args.run(),
            Command::DetermineStockfishElo(args) => args.run(),
            Command::SolvePuzzles(args) => args.run(),
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    fn parse(args: &[&str]) -> Command {
        Cli::try_parse_from(std::iter::once("chess").chain(args.iter().copied()))
            .expect("arguments should parse")
            .command
    }

    #[test]
    fn test_cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn test_commands_parse() {
        assert!(matches!(parse(&["play"]), Command::Play(_)));
        assert!(matches!(
            parse(&["play", "-c", "white", "-d", "3"]),
            Command::Play(_)
        ));
        assert!(matches!(
            parse(&["watch", "--depth", "2"]),
            Command::Watch(_)
        ));
        assert!(matches!(parse(&["pvp"]), Command::Pvp(_)));
        assert!(matches!(parse(&["web"]), Command::Web(_)));
        assert!(matches!(
            parse(&[
                "web",
                "--movetime",
                "500",
                "-c",
                "black",
                "--port",
                "8080",
                "--host",
                "::1",
                "--no-open",
                "--no-book"
            ]),
            Command::Web(_)
        ));
        assert!(matches!(parse(&["uci"]), Command::Uci(_)));
        let fen = "1Q6/8/8/8/8/k1K5/8/8 w - - 0 1";
        assert!(matches!(
            parse(&["best-move", "--fen", fen]),
            Command::BestMove(_)
        ));
        assert!(matches!(
            parse(&["dev", "perft", "-d", "3"]),
            Command::Dev(DevCommand::Perft(_))
        ));
        assert!(matches!(
            parse(&["dev", "search-bench", "--list"]),
            Command::Dev(DevCommand::SearchBench(_))
        ));
        assert!(matches!(
            parse(&["dev", "bench", "-d", "5"]),
            Command::Dev(DevCommand::Bench(_))
        ));
        assert!(matches!(
            parse(&["dev", "elo", "--no-tui"]),
            Command::Dev(DevCommand::Elo(_))
        ));
        assert!(matches!(
            parse(&["dev", "puzzles", "--tier", "1"]),
            Command::Dev(DevCommand::Puzzles(_))
        ));
    }

    #[test]
    fn test_old_command_names_still_parse() {
        let fen = "1Q6/8/8/8/8/k1K5/8/8 w - - 0 1";
        assert!(matches!(
            parse(&["calculate-best-move", "--fen", fen]),
            Command::BestMove(_)
        ));
        assert!(matches!(
            parse(&["count-positions", "-d", "3", "-s", "alpha-beta"]),
            Command::CountPositions(_)
        ));
        assert!(matches!(
            parse(&["benchmark-alpha-beta", "--list"]),
            Command::BenchmarkAlphaBeta(_)
        ));
        assert!(matches!(
            parse(&["determine-stockfish-elo", "-s", "1500"]),
            Command::DetermineStockfishElo(_)
        ));
        assert!(matches!(
            parse(&["solve-puzzles", "-t", "2"]),
            Command::SolvePuzzles(_)
        ));
    }

    #[test]
    fn test_invalid_arguments_are_rejected() {
        for args in [
            vec!["best-move"],
            vec!["best-move", "--fen", "not a fen"],
            vec!["play", "--color", "green"],
            vec!["web", "--color", "green"],
            vec!["web", "--depth", "3", "--movetime", "100"],
            vec!["web", "--movetime", "0"],
            vec!["web", "--host", "not-an-address"],
            vec!["dev", "perft", "--strategy", "random"],
            vec!["unknown-command"],
        ] {
            let result = Cli::try_parse_from(std::iter::once("chess").chain(args.clone()));
            assert!(result.is_err(), "{args:?} should be rejected");
        }
    }

    /// Returns the default values of argument `id` of the command at `path`.
    fn defaults(path: &[&str], id: &str) -> Vec<String> {
        let mut command = Cli::command();
        for name in path {
            command = command
                .find_subcommand(name)
                .unwrap_or_else(|| panic!("no command {name}"))
                .clone();
        }
        command
            .get_arguments()
            .find(|argument| argument.get_id() == id)
            .unwrap_or_else(|| panic!("no argument {id} in {path:?}"))
            .get_default_values()
            .iter()
            .map(|value| value.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn test_default_values() {
        let expected: &[(&[&str], &str, &str)] = &[
            (&["play"], "depth", "6"),
            (&["play"], "color", "random"),
            (&["watch"], "depth", "6"),
            (&["web"], "depth", "6"),
            (&["web"], "color", "random"),
            (&["web"], "port", "0"),
            (&["web"], "host", "127.0.0.1"),
            (&["best-move"], "depth", "4"),
            (&["dev", "perft"], "depth", "4"),
            (&["dev", "perft"], "strategy", "all"),
            (&["dev", "search-bench"], "depth", "4"),
            (&["dev", "bench"], "depth", "10"),
            (&["dev", "elo"], "depth", "4"),
            (&["dev", "elo"], "starting_elo", "1320"),
            (&["dev", "elo"], "time_limit", "1000"),
        ];
        for (path, id, value) in expected {
            assert_eq!(defaults(path, id), vec![value.to_string()], "{path:?} {id}");
        }
        let fen = defaults(&["play"], "starting_position");
        assert_eq!(
            fen,
            vec![chess::board::fen::STARTING_POSITION_FEN.to_string()]
        );
    }

    #[test]
    fn test_best_move_requires_fen() {
        let command = Cli::command();
        let best_move = command
            .find_subcommand("best-move")
            .expect("best-move exists");
        let fen = best_move
            .get_arguments()
            .find(|argument| argument.get_id() == "starting_position")
            .expect("--fen exists");
        assert!(fen.is_required_set());
    }

    #[test]
    fn test_old_command_names_have_the_same_arguments() {
        let pairs: &[(&[&str], &str)] = &[
            (&["dev", "perft"], "count-positions"),
            (&["dev", "search-bench"], "benchmark-alpha-beta"),
            (&["dev", "elo"], "determine-stockfish-elo"),
            (&["dev", "puzzles"], "solve-puzzles"),
        ];
        let argument_ids = |command: &clap::Command| -> Vec<String> {
            command
                .get_arguments()
                .map(|argument| argument.get_id().to_string())
                .collect()
        };
        for (new_path, old_name) in pairs {
            let mut new_command = Cli::command();
            for name in *new_path {
                new_command = new_command
                    .find_subcommand(name)
                    .expect("command exists")
                    .clone();
            }
            let old_command = Cli::command()
                .find_subcommand(old_name)
                .expect("old name")
                .clone();
            assert_eq!(
                argument_ids(&new_command),
                argument_ids(&old_command),
                "{old_name}"
            );
        }
    }

    #[test]
    fn test_depth_zero_is_rejected() {
        for args in [
            vec!["play", "-d", "0"],
            vec!["watch", "-d", "0"],
            vec![
                "best-move",
                "--fen",
                "8/8/8/8/8/8/8/K6k w - - 0 1",
                "-d",
                "0",
            ],
            vec!["dev", "perft", "-d", "0"],
            vec!["dev", "puzzles", "-t", "4"],
        ] {
            let result = Cli::try_parse_from(std::iter::once("chess").chain(args.clone()));
            assert!(result.is_err(), "{args:?} should be rejected");
        }
    }

    #[test]
    fn test_best_move_fails_without_legal_moves() {
        // Black is checkmated, so there is no best move.
        let command = parse(&["best-move", "--fen", "7k/5KQ1/8/8/8/8/8/8 b - - 0 1"]);
        let Command::BestMove(args) = command else {
            panic!("expected best-move");
        };
        assert!(args.run().is_err());
    }

    #[test]
    fn test_help_hides_old_command_names() {
        let help = Cli::command().render_help().to_string();
        for old_name in [
            "calculate-best-move",
            "count-positions",
            "benchmark-alpha-beta",
            "determine-stockfish-elo",
            "solve-puzzles",
        ] {
            assert!(!help.contains(old_name), "help should not show {old_name}");
        }
        assert!(help.contains("best-move"));
        assert!(help.contains("dev"));
    }
}
