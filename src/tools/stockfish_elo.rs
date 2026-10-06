//! Estimates the Elo rating of the engine with games against Stockfish.

use std::fmt::Write;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context;
use common::bitboard::*;
use crossterm::{cursor, execute, terminal};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::widgets::{Block, Borders, Paragraph};

use super::stockfish_interface::Stockfish;
use crate::board::Board;
use crate::board::color::Color;
use crate::board::piece::Piece;
use crate::game::engine::{Engine, EngineConfig};
use crate::move_generator::GameEnding;
use crate::tui::Theme;
use crate::tui::board_widget::BoardWidget;

const GAMES_PER_ELO: usize = 10;
const ELO_INCREMENT: u32 = 25;

/// Estimates the Elo rating of the engine with games against Stockfish.
///
/// After each set of games, the Stockfish Elo goes up or down by `ELO_INCREMENT`, until the
/// engine scores about 50%.
///
/// # Errors
///
/// Returns an error if Stockfish is not installed, or if the terminal UI cannot start.
///
/// # Panics
///
/// Panics if the engine cannot send the Elo setting to Stockfish or read its reply, for example
/// if Stockfish stopped.
pub fn determine_stockfish_elo(
    depth: u8,
    starting_elo: u32,
    no_tui: bool,
    time_limit_ms: u64,
) -> anyhow::Result<()> {
    let mut stockfish = Stockfish::new()
        .context("Stockfish not found. Install Stockfish and add it to your PATH")?;

    let mut renderer: Box<dyn EloRenderer> = if no_tui {
        Box::new(HeadlessRenderer)
    } else {
        Box::new(EloTui::new().context("failed to start the terminal UI")?)
    };

    let min_elo = stockfish.min_elo();
    let mut current_elo = starting_elo.max(min_elo);
    let mut engine_total_time = Duration::new(0, 0);
    let mut stockfish_total_time = Duration::new(0, 0);

    loop {
        stockfish.set_elo(current_elo).unwrap();

        let mut level_wins = 0;
        let mut level_losses = 0;
        let mut level_draws = 0;
        let mut level_games = 0;

        for _ in 0..GAMES_PER_ELO {
            let stats = EloStats {
                current_elo,
                wins: level_wins,
                losses: level_losses,
                draws: level_draws,
                total_games: level_games,
                engine_total_time,
                stockfish_total_time,
            };

            let (result, engine_time, sf_time) = play_game(
                &mut stockfish,
                depth,
                time_limit_ms,
                renderer.as_mut(),
                &stats,
            );
            engine_total_time += engine_time;
            stockfish_total_time += sf_time;

            match result {
                GameResult::Win => level_wins += 1,
                GameResult::Loss => level_losses += 1,
                GameResult::Draw => level_draws += 1,
                GameResult::Cancelled => {
                    let final_stats = EloStats {
                        current_elo,
                        wins: level_wins,
                        losses: level_losses,
                        draws: level_draws,
                        total_games: level_wins + level_losses + level_draws,
                        engine_total_time,
                        stockfish_total_time,
                    };
                    renderer.render_final(&final_stats).ok();
                    return Ok(());
                }
            }
            level_games += 1;

            if is_elo_determined(level_wins, level_draws, level_games) {
                let final_stats = EloStats {
                    current_elo,
                    wins: level_wins,
                    losses: level_losses,
                    draws: level_draws,
                    total_games: level_games,
                    engine_total_time,
                    stockfish_total_time,
                };
                renderer.render_final(&final_stats).ok();
                return Ok(());
            }
        }

        // Use chess score rate: wins count 1, draws count 0.5
        let score = level_wins as f32 + level_draws as f32 * 0.5;
        if score > level_games as f32 * 0.5 {
            current_elo += ELO_INCREMENT;
        } else if current_elo <= min_elo {
            // Can't go below Stockfish's minimum -- report this as the floor
            let final_stats = EloStats {
                current_elo: min_elo,
                wins: level_wins,
                losses: level_losses,
                draws: level_draws,
                total_games: level_games,
                engine_total_time,
                stockfish_total_time,
            };
            renderer.render_final(&final_stats).ok();
            return Ok(());
        } else {
            current_elo = current_elo.saturating_sub(ELO_INCREMENT).max(min_elo);
        }
    }
}

fn play_game(
    stockfish: &mut Stockfish,
    depth: u8,
    time_limit_ms: u64,
    renderer: &mut dyn EloRenderer,
    stats: &EloStats,
) -> (GameResult, Duration, Duration) {
    let mut engine = Engine::with_config(EngineConfig {
        search_depth: depth,
        starting_position: Board::default(),
    });
    let mut moves = Vec::new();
    let mut engine_time = Duration::new(0, 0);
    let mut stockfish_time = Duration::new(0, 0);

    let engine_color = Color::random();

    // Share a cancellation flag between the polling thread and the engine's search.
    // Setting this flag both aborts the engine's iterative deepening (via stop_flag)
    // and is checked between moves.
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop_flag = engine.search_stop_flag();

    // Spawn a background thread that polls for Ctrl-C during the entire game.
    // In TUI mode (raw mode enabled), Ctrl-C is a key event, not SIGINT.
    let poll_cancelled = cancelled.clone();
    let poll_stop = stop_flag.clone();
    let poll_thread = if renderer.uses_raw_mode() {
        Some(std::thread::spawn(move || {
            while !poll_cancelled.load(Ordering::Relaxed) {
                if crossterm::event::poll(Duration::from_millis(50)).unwrap_or(false)
                    && let Ok(crossterm::event::Event::Key(key)) = crossterm::event::read()
                    && key.code == crossterm::event::KeyCode::Char('c')
                    && key
                        .modifiers
                        .contains(crossterm::event::KeyModifiers::CONTROL)
                {
                    poll_cancelled.store(true, Ordering::Relaxed);
                    poll_stop.store(true, Ordering::Relaxed);
                    return;
                }
            }
        }))
    } else {
        None
    };

    let result = play_game_loop(
        &mut engine,
        stockfish,
        time_limit_ms,
        &mut moves,
        &mut engine_time,
        &mut stockfish_time,
        engine_color,
        &cancelled,
        renderer,
        stats,
    );

    // Signal polling thread to exit and wait for it
    cancelled.store(true, Ordering::Relaxed);
    if let Some(thread) = poll_thread {
        let _ = thread.join();
    }
    // Clear the engine's stop flag so it doesn't affect future games
    stop_flag.store(false, Ordering::Relaxed);

    (result, engine_time, stockfish_time)
}

#[allow(clippy::too_many_arguments)]
fn play_game_loop(
    engine: &mut Engine,
    stockfish: &mut Stockfish,
    time_limit_ms: u64,
    moves: &mut Vec<String>,
    engine_time: &mut Duration,
    stockfish_time: &mut Duration,
    engine_color: Color,
    cancelled: &AtomicBool,
    renderer: &mut dyn EloRenderer,
    stats: &EloStats,
) -> GameResult {
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return GameResult::Cancelled;
        }

        if let Some(result) = engine.check_game_over() {
            return match result {
                GameEnding::Checkmate => {
                    if engine.board().turn() == engine_color {
                        GameResult::Loss
                    } else {
                        GameResult::Win
                    }
                }
                _ => GameResult::Draw,
            };
        }

        let start_time = Instant::now();
        let current_turn = engine.board().turn();

        if current_turn == engine_color {
            match engine.make_best_move_with_time_limit(Duration::from_millis(time_limit_ms)) {
                Ok(chess_move) => {
                    *engine_time += start_time.elapsed();
                    moves.push(chess_move.to_uci());
                }
                Err(_) => {
                    if cancelled.load(Ordering::Relaxed) {
                        return GameResult::Cancelled;
                    }
                    return GameResult::Draw;
                }
            }
        } else {
            let (sf_move, sf_time) = match stockfish.get_best_move(&moves.join(" "), time_limit_ms)
            {
                Ok(result) => result,
                Err(_) => return GameResult::Draw,
            };
            *stockfish_time += Duration::from_millis(sf_time);

            let from = match Square::from_algebraic(&sf_move[0..2]) {
                Some(sq) => sq,
                None => return GameResult::Draw,
            };
            let to = match Square::from_algebraic(&sf_move[2..4]) {
                Some(sq) => sq,
                None => return GameResult::Draw,
            };
            let promotion = sf_move.chars().nth(4).map(|c| match c {
                'r' => Piece::Rook,
                'b' => Piece::Bishop,
                'n' => Piece::Knight,
                // 'q' and any unknown character promote to a queen.
                _ => Piece::Queen,
            });

            match engine.make_move_by_squares_with_promotion(from, to, promotion) {
                Ok(chess_move) => moves.push(chess_move.to_uci()),
                Err(e) => {
                    let valid_moves = engine.get_valid_moves();
                    let valid_uci: Vec<String> =
                        valid_moves.iter().map(|(m, _)| m.to_uci()).collect();
                    eprintln!(
                        "Board desync with Stockfish: {}\n  \
                         FEN: {}\n  \
                         SF move: {}\n  \
                         Turn: {:?}\n  \
                         Move list: {}\n  \
                         Valid moves: {:?}",
                        e,
                        engine.board().to_fen(),
                        sf_move,
                        engine.board().turn(),
                        moves.join(" "),
                        valid_uci
                    );
                    return GameResult::Draw;
                }
            }
        }

        // Render the current game state
        let game_state = GameState {
            engine_color,
            engine_time: *engine_time,
            stockfish_time: *stockfish_time,
        };
        renderer.render(engine, &game_state, stats).ok();

        engine.board_mut().toggle_turn();
        engine.record_position_hash();
    }
}

/// Check if ELO is determined using chess score rate (wins=1, draws=0.5).
fn is_elo_determined(wins: usize, draws: usize, total_games: usize) -> bool {
    if total_games < GAMES_PER_ELO {
        return false;
    }
    let score_rate = (wins as f32 + draws as f32 * 0.5) / total_games as f32;
    (score_rate - 0.5).abs() < 0.1
}

enum GameResult {
    Win,
    Loss,
    Draw,
    Cancelled,
}

/// Statistics for ELO determination progress
struct EloStats {
    current_elo: u32,
    wins: usize,
    losses: usize,
    draws: usize,
    total_games: usize,
    engine_total_time: Duration,
    stockfish_total_time: Duration,
}

/// Game state for rendering
struct GameState {
    engine_color: Color,
    engine_time: Duration,
    stockfish_time: Duration,
}

/// Rendering abstraction for ELO determination progress
trait EloRenderer {
    fn render(
        &mut self,
        engine: &Engine,
        game_state: &GameState,
        elo_stats: &EloStats,
    ) -> io::Result<()>;

    fn render_final(&mut self, elo_stats: &EloStats) -> io::Result<()>;

    /// Whether this renderer uses raw mode (requiring crossterm event polling for Ctrl-C)
    fn uses_raw_mode(&self) -> bool;
}

/// Headless renderer that prints progress to stdout
struct HeadlessRenderer;

impl EloRenderer for HeadlessRenderer {
    fn render(
        &mut self,
        engine: &Engine,
        game_state: &GameState,
        elo_stats: &EloStats,
    ) -> io::Result<()> {
        // Print a summary line after each game completes (when move count resets).
        // We detect "new game" by checking if the board is near starting position.
        let move_count = engine.move_history().len();
        if move_count <= 1 && elo_stats.total_games > 0 {
            let score_rate = (elo_stats.wins as f32 + elo_stats.draws as f32 * 0.5)
                / elo_stats.total_games as f32
                * 100.0;
            println!(
                "  ELO {} | Game {} | W/L/D: {}/{}/{} | Score: {:.1}% | \
                 Engine: {:.1}s | SF: {:.1}s",
                elo_stats.current_elo,
                elo_stats.total_games,
                elo_stats.wins,
                elo_stats.losses,
                elo_stats.draws,
                score_rate,
                game_state.engine_time.as_secs_f64(),
                game_state.stockfish_time.as_secs_f64(),
            );
        }
        Ok(())
    }

    fn uses_raw_mode(&self) -> bool {
        false
    }

    fn render_final(&mut self, elo_stats: &EloStats) -> io::Result<()> {
        let score_rate = if elo_stats.total_games > 0 {
            (elo_stats.wins as f32 + elo_stats.draws as f32 * 0.5) / elo_stats.total_games as f32
                * 100.0
        } else {
            0.0
        };
        println!("\nELO DETERMINATION COMPLETE");
        println!("Final ELO: {}", elo_stats.current_elo);
        println!(
            "Games: {} | W/L/D: {}/{}/{} | Score: {:.1}%",
            elo_stats.total_games, elo_stats.wins, elo_stats.losses, elo_stats.draws, score_rate
        );
        Ok(())
    }
}

/// TUI for ELO determination
struct EloTui {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
    theme: Theme,
}

impl EloTui {
    fn new() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let stdout = io::stdout();
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;

        Ok(Self {
            terminal,
            theme: Theme::default(),
        })
    }

    fn render_game_info(
        frame: &mut ratatui::Frame<'_>,
        area: Rect,
        engine: &Engine,
        game_state: &GameState,
        theme: &Theme,
    ) {
        let mut info_text = String::new();

        // FEN
        write!(info_text, "FEN: {}\n\n", engine.board().to_fen()).unwrap();

        // Turn
        write!(info_text, "Turn: {}\n\n", engine.board().turn()).unwrap();

        // Colors
        writeln!(info_text, "Engine: {}", game_state.engine_color).unwrap();
        write!(
            info_text,
            "Stockfish: {}\n\n",
            game_state.engine_color.opposite()
        )
        .unwrap();

        // Engine stats
        let stats = engine.get_search_stats();
        info_text.push_str("Engine Stats:\n");
        writeln!(info_text, "  Depth: {}", stats.depth).unwrap();

        if stats.positions_searched > 0 {
            writeln!(
                info_text,
                "  Nodes: {}",
                format_number(stats.positions_searched as u64)
            )
            .unwrap();
        } else {
            info_text.push_str("  Nodes: -\n");
        }

        if let Some(duration) = stats.last_search_duration {
            writeln!(info_text, "  Time: {:.2}s", duration.as_secs_f64()).unwrap();
        } else {
            info_text.push_str("  Time: -\n");
        }

        if let Some(score) = stats.last_score {
            writeln!(info_text, "  Score: {score}").unwrap();
        } else {
            info_text.push_str("  Score: -\n");
        }

        let paragraph = Paragraph::new(info_text)
            .block(Block::default().borders(Borders::ALL).title("Game Info"))
            .style(theme.text_style());

        frame.render_widget(paragraph, area);
    }

    fn render_elo_stats(
        frame: &mut ratatui::Frame<'_>,
        area: Rect,
        game_state: &GameState,
        elo_stats: &EloStats,
        theme: &Theme,
    ) {
        let score_rate = if elo_stats.total_games > 0 {
            (elo_stats.wins as f32 + elo_stats.draws as f32 * 0.5) / elo_stats.total_games as f32
                * 100.0
        } else {
            0.0
        };

        let avg_engine_time = if elo_stats.total_games > 0 {
            elo_stats.engine_total_time.as_millis() as f32 / elo_stats.total_games as f32
        } else {
            0.0
        };

        let avg_stockfish_time = if elo_stats.total_games > 0 {
            elo_stats.stockfish_total_time.as_millis() as f32 / elo_stats.total_games as f32
        } else {
            0.0
        };

        let stats_text = format!(
            "Target ELO: {}  │  Games: {}  │  W/L/D: {}/{}/{}  │  Score: {:.1}%\n\
             Engine avg: {:.0}ms  │  Stockfish avg: {:.0}ms\n\
             \n\
             Current game timings:\n\
             Engine: {:.0}ms  │  Stockfish: {:.0}ms",
            elo_stats.current_elo,
            elo_stats.total_games,
            elo_stats.wins,
            elo_stats.losses,
            elo_stats.draws,
            score_rate,
            avg_engine_time,
            avg_stockfish_time,
            game_state.engine_time.as_millis(),
            game_state.stockfish_time.as_millis()
        );

        let paragraph = Paragraph::new(stats_text)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("ELO Determination Progress"),
            )
            .style(theme.text_style());

        frame.render_widget(paragraph, area);
    }
}

impl EloRenderer for EloTui {
    fn render(
        &mut self,
        engine: &Engine,
        game_state: &GameState,
        elo_stats: &EloStats,
    ) -> io::Result<()> {
        self.terminal.clear()?;

        let theme = &self.theme;
        self.terminal.draw(|f| {
            let size = f.area();

            let main_chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(10), Constraint::Length(10)])
                .split(size);

            let board_chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
                .split(main_chunks[0]);

            let board_widget = BoardWidget::new(engine.board(), theme);
            f.render_widget(board_widget, board_chunks[0]);

            Self::render_game_info(f, board_chunks[1], engine, game_state, theme);
            Self::render_elo_stats(f, main_chunks[1], game_state, elo_stats, theme);
        })?;

        Ok(())
    }

    fn uses_raw_mode(&self) -> bool {
        true
    }

    fn render_final(&mut self, elo_stats: &EloStats) -> io::Result<()> {
        self.terminal.clear()?;

        let theme = &self.theme;
        self.terminal.draw(|f| {
            let size = f.area();
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(size);

            let score_rate = if elo_stats.total_games > 0 {
                (elo_stats.wins as f32 + elo_stats.draws as f32 * 0.5)
                    / elo_stats.total_games as f32
                    * 100.0
            } else {
                0.0
            };
            let final_text = format!(
                "ELO DETERMINATION COMPLETE\n\
                 \n\
                 Final ELO: {}\n\
                 \n\
                 Total Games: {}\n\
                 Wins: {}\n\
                 Losses: {}\n\
                 Draws: {}\n\
                 Score: {:.1}%\n\
                 \n\
                 Press any key to exit...",
                elo_stats.current_elo,
                elo_stats.total_games,
                elo_stats.wins,
                elo_stats.losses,
                elo_stats.draws,
                score_rate
            );

            let paragraph = Paragraph::new(final_text)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title("ELO Determination Results"),
                )
                .style(theme.text_style());

            f.render_widget(paragraph, chunks[0]);
        })?;

        // Wait for key press
        loop {
            if crossterm::event::poll(Duration::from_millis(100))?
                && let crossterm::event::Event::Key(_) = crossterm::event::read()?
            {
                break;
            }
        }

        Ok(())
    }
}

impl Drop for EloTui {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            terminal::Clear(terminal::ClearType::All),
            cursor::MoveTo(0, 0)
        );
        let _ = terminal::disable_raw_mode();
    }
}

/// Format large numbers with thousand separators
fn format_number(n: u64) -> String {
    let s = n.to_string();
    let mut result = String::new();
    for (i, c) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push(',');
        }
        result.push(c);
    }
    result.chars().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- is_elo_determined tests (uses score rate: wins=1, draws=0.5) ---

    #[test]
    fn test_is_elo_determined_50_percent_score_rate() {
        // 5 wins, 0 draws, 5 losses -> score = 5/10 = 50%
        assert!(
            is_elo_determined(5, 0, 10),
            "50% score rate at 10 games should be determined"
        );
    }

    #[test]
    fn test_is_elo_determined_draws_count_half() {
        // 4 wins, 2 draws, 4 losses -> score = (4+1)/10 = 50%
        assert!(
            is_elo_determined(4, 2, 10),
            "4W/2D/4L = 50% score rate should be determined"
        );
    }

    #[test]
    fn test_is_elo_determined_high_score_rate() {
        // 8 wins, 0 draws -> score = 8/10 = 80%
        assert!(
            !is_elo_determined(8, 0, 10),
            "80% score rate should not be determined"
        );
    }

    #[test]
    fn test_is_elo_determined_low_score_rate() {
        // 2 wins, 0 draws -> score = 2/10 = 20%
        assert!(
            !is_elo_determined(2, 0, 10),
            "20% score rate should not be determined"
        );
    }

    #[test]
    fn test_is_elo_determined_insufficient_games() {
        assert!(
            !is_elo_determined(3, 0, 5),
            "Only 5 games should not be determined"
        );
    }

    #[test]
    fn test_is_elo_determined_many_draws_is_determined() {
        // 3 wins, 4 draws, 3 losses -> score = (3+2)/10 = 50%
        assert!(
            is_elo_determined(3, 4, 10),
            "3W/4D/3L = 50% score rate should be determined"
        );
    }
}
