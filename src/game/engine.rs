//! The `Engine` type: the game state, the opening book, and the search, for one game.

use std::time::Duration;

use common::bitboard::Square;
use thiserror::Error;

use crate::alpha_beta_searcher::{SearchContext, SearchError};
use crate::board::Board;
use crate::board::color::Color;
use crate::board::error::BoardError;
use crate::board::fen::FenParseError;
use crate::board::piece::Piece;
use crate::book::{Book, BookMove};
use crate::chess_move::algebraic_notation::enumerate_candidate_moves_with_algebraic_notation;
use crate::chess_move::chess_move::ChessMove;
use crate::chess_search::{clear_move_history, search_best_move_with_contempt};
use crate::game::record::{GameRecord, parse_uci_move};
use crate::move_generator::{self, GameEnding, MoveGenerator};
use crate::{evaluate, tunable};

/// Core engine state and configuration
#[derive(Clone)]
pub struct EngineConfig {
    pub search_depth: u8,
    pub starting_position: Board,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            search_depth: 4, // Default search depth
            starting_position: Board::default(),
        }
    }
}

/// Represents a move in the game history with its notation and score
#[derive(Clone, Debug)]
pub struct MoveHistoryEntry {
    pub chess_move: ChessMove,
    pub notation: String,
    pub score: Option<i16>,
}

/// Game state and runtime info
#[derive(Clone)]
pub struct GameState {
    board: Board,
    /// The start position of the game, in FEN notation.
    start_fen: String,
    move_history: Vec<MoveHistoryEntry>,
    position_hashes: Vec<u64>,
    last_score: Option<i16>,
    opening_deviation_move: Option<usize>,
    last_known_opening: Option<String>,
}

impl Default for GameState {
    fn default() -> Self {
        Self::new(Board::default())
    }
}

impl GameState {
    fn new(starting_position: Board) -> Self {
        let initial_hash = starting_position.current_position_hash();
        Self {
            start_fen: starting_position.to_fen(),
            board: starting_position,
            move_history: Vec::new(),
            position_hashes: vec![initial_hash],
            last_score: None,
            opening_deviation_move: None,
            last_known_opening: None,
        }
    }
}

#[derive(Error, Debug)]
pub enum EngineError {
    #[error("Invalid move")]
    InvalidMove,
    #[error("Board error: {error:?}")]
    BoardError { error: BoardError },
    #[error("Search error: {error:?}")]
    SearchError { error: SearchError },
    #[error("Invalid FEN: {error}")]
    InvalidFen { error: FenParseError },
}

/// The main chess engine that manages game state and provides move generation/analysis
pub struct Engine {
    state: GameState,
    book: Book,
    use_book: bool,
    move_generator: MoveGenerator,
    search_context: SearchContext<ChessMove>,
    /// The thread pool for the parallel root search. `None` uses the global Rayon pool.
    thread_pool: Option<rayon::ThreadPool>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::with_config(EngineConfig::default())
    }
}

impl Engine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_config(config: EngineConfig) -> Self {
        Self {
            state: GameState::new(config.starting_position),
            book: Book::default(),
            use_book: true,
            move_generator: MoveGenerator::default(),
            search_context: SearchContext::new(config.search_depth),
            thread_pool: None,
        }
    }

    /// Sets a new position and clears the game history. The transposition table and the
    /// settings stay. Use this between the moves of one game.
    pub fn set_position(&mut self, board: Board) {
        self.state = GameState::new(board);
    }

    /// Prepares for a new game from `starting_position`. Clears the transposition table, the killer
    /// moves, the move ordering history, and the search statistics. The settings stay.
    pub fn new_game(&mut self, starting_position: Board) {
        self.state = GameState::new(starting_position);
        self.search_context.reset_stats();
        clear_move_history();
    }

    /// Replaces the transposition table with an empty table of about `size_mb` megabytes.
    pub fn set_hash_mb(&mut self, size_mb: usize) {
        self.search_context.set_tt_size_mb(size_mb);
    }

    /// Sets the number of search threads. With 1 thread, the root search is sequential and runs
    /// on the calling thread.
    ///
    /// # Errors
    ///
    /// Returns an error if the operating system cannot start the threads.
    pub fn set_threads(&mut self, threads: usize) -> Result<(), rayon::ThreadPoolBuildError> {
        if threads <= 1 {
            self.search_context.set_parallel(false);
            self.thread_pool = None;
        } else {
            self.thread_pool = Some(
                rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()?,
            );
            self.search_context.set_parallel(true);
        }
        Ok(())
    }

    /// Turns the opening book on or off.
    pub fn set_use_book(&mut self, use_book: bool) {
        self.use_book = use_book;
    }

    pub fn board(&self) -> &Board {
        &self.state.board
    }

    pub fn board_mut(&mut self) -> &mut Board {
        &mut self.state.board
    }

    pub fn get_valid_moves(&mut self) -> Vec<(ChessMove, String)> {
        let board = &mut self.state.board;
        let current_turn = board.turn();
        enumerate_candidate_moves_with_algebraic_notation(board, current_turn, &self.move_generator)
    }

    pub fn check_game_over(&mut self) -> Option<GameEnding> {
        let turn = self.state.board.turn();
        move_generator::game_ending(
            &mut self.state.board,
            &self.move_generator,
            turn,
            &self.state.position_hashes,
        )
    }

    /// Returns true if the side to move is in check.
    pub fn is_in_check(&self) -> bool {
        move_generator::current_player_is_in_check(&self.state.board, &self.move_generator)
    }

    pub fn position_hashes(&self) -> &[u64] {
        &self.state.position_hashes
    }

    /// Makes the legal move from `from` to `to`. Use `make_move_by_squares_with_promotion` to
    /// select a promotion piece.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::InvalidMove` if no legal move goes from `from` to `to`, and
    /// `EngineError::BoardError` if the move cannot be applied.
    pub fn make_move_by_squares(
        &mut self,
        from: Square,
        to: Square,
    ) -> Result<ChessMove, EngineError> {
        self.make_move_by_squares_with_promotion(from, to, None)
    }

    /// Makes the legal move from `from` to `to`. For a pawn promotion, `promotion` selects the new
    /// piece.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::InvalidMove` if no legal move matches, and `EngineError::BoardError`
    /// if the move cannot be applied.
    pub fn make_move_by_squares_with_promotion(
        &mut self,
        from: Square,
        to: Square,
        promotion: Option<Piece>,
    ) -> Result<ChessMove, EngineError> {
        self.make_legal_move(|m, _| moves_between(m, from, to, promotion))
    }

    /// Makes the legal move with the given algebraic notation, for example `Nf3`.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::InvalidMove` if no legal move has this notation, and
    /// `EngineError::BoardError` if the move cannot be applied.
    pub fn make_move_algebraic(&mut self, algebraic: String) -> Result<ChessMove, EngineError> {
        self.make_legal_move(|_, notation| notation == algebraic)
    }

    /// Makes the legal move with the given UCI notation, for example `e2e4` or `e7e8q`.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::InvalidMove` if the text is not a UCI move or no legal move matches,
    /// and `EngineError::BoardError` if the move cannot be applied.
    pub fn make_move_uci(&mut self, uci: &str) -> Result<ChessMove, EngineError> {
        let parsed = parse_uci_move(uci).ok_or(EngineError::InvalidMove)?;
        // A UCI move without a promotion piece does not match a promotion.
        let promotion = parsed.promotion;
        self.make_legal_move(|m, _| {
            moves_between(m, parsed.from, parsed.to, promotion)
                && (promotion.is_some() || promotion_piece(m).is_none())
        })
    }

    /// Returns the game so far: the start position and the moves in UCI notation.
    pub fn record(&self) -> GameRecord {
        GameRecord {
            start_fen: self.state.start_fen.clone(),
            moves: self
                .state
                .move_history
                .iter()
                .map(|entry| entry.chess_move.to_uci())
                .collect(),
        }
    }

    /// Replaces the game with `record`: sets its start position and makes its moves. The
    /// transposition table and the settings stay. The move history has no scores, because the
    /// engine does not search during the replay.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::InvalidFen` if the start position is not valid FEN, and the errors of
    /// `make_move_uci` if a move is not legal. On an error, the game does not change.
    pub fn load_record(&mut self, record: &GameRecord) -> Result<(), EngineError> {
        let board: Board = record
            .start_fen
            .parse()
            .map_err(|error| EngineError::InvalidFen { error })?;
        let saved = std::mem::replace(&mut self.state, GameState::new(board));
        for uci in &record.moves {
            if let Err(error) = self.make_move_uci(uci) {
                self.state = saved;
                return Err(error);
            }
        }
        Ok(())
    }

    /// Takes back the last `plies` moves, or all moves if the game has fewer. Returns the number
    /// of moves that it took back. The moves that stay keep their scores. The transposition table
    /// and the settings stay.
    ///
    /// # Panics
    ///
    /// Panics if the engine cannot replay the moves that stay. That is a bug, because the engine
    /// made these moves.
    pub fn undo(&mut self, plies: usize) -> usize {
        let mut record = self.record();
        let keep = record.moves.len().saturating_sub(plies);
        let taken = record.moves.len() - keep;
        record.moves.truncate(keep);
        let scores: Vec<Option<i16>> = self.state.move_history[..keep]
            .iter()
            .map(|entry| entry.score)
            .collect();

        self.load_record(&record)
            .expect("the engine should replay the moves that it made");
        for (entry, score) in self.state.move_history.iter_mut().zip(&scores) {
            entry.score = *score;
        }
        self.state.last_score = scores.last().copied().flatten();
        taken
    }

    /// Returns the best move for the side to move, but does not make it. The engine uses a book
    /// move if one exists. If not, it searches.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::SearchError` if the search fails, for example if there are no legal
    /// moves, or if another thread sets the stop flag before the search completes one depth.
    ///
    /// # Panics
    ///
    /// Panics if the search cannot apply or undo a generated move.
    pub fn get_best_move(&mut self) -> Result<ChessMove, EngineError> {
        if let Some(chess_move) = self.get_book_move() {
            return Ok(chess_move);
        }
        self.run_search()
    }

    /// Finds the best move and makes it.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::SearchError` if the search fails.
    ///
    /// # Panics
    ///
    /// Panics if the best move is not a legal move or cannot be applied. That is a bug.
    pub fn make_best_move(&mut self) -> Result<ChessMove, EngineError> {
        let best_move = self.get_best_move()?;
        Ok(self.make_found_move(&best_move))
    }

    /// Finds the best move in `time_limit` and makes it.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::SearchError` if the search fails.
    ///
    /// # Panics
    ///
    /// Panics if the best move is not a legal move or cannot be applied. That is a bug.
    pub fn make_best_move_with_time_limit(
        &mut self,
        time_limit: Duration,
    ) -> Result<ChessMove, EngineError> {
        let best_move = self.get_best_move_with_time_limit(time_limit)?;
        Ok(self.make_found_move(&best_move))
    }

    pub fn get_score(&mut self, current_turn: Color) -> i16 {
        evaluate::score(&mut self.state.board, &self.move_generator, current_turn, 0)
    }

    /// Returns the number of filled transposition table buckets and the number of buckets. It
    /// reads the whole table, so call it between searches, not in a loop.
    pub fn tt_usage(&self) -> (usize, usize) {
        (
            self.search_context.tt_size(),
            self.search_context.tt_capacity(),
        )
    }

    /// Returns the number of threads that the root search uses.
    pub fn search_threads(&self) -> usize {
        if !self.search_context.is_parallel() {
            return 1;
        }
        self.thread_pool.as_ref().map_or_else(
            rayon::current_num_threads,
            rayon::ThreadPool::current_num_threads,
        )
    }

    pub fn get_search_stats(&self) -> SearchStats {
        SearchStats {
            positions_searched: self.search_context.searched_position_count(),
            depth: self.search_context.search_depth(),
            completed_depth: self.search_context.last_completed_depth(),
            last_score: self.state.last_score,
            last_search_duration: self.search_context.last_search_duration(),
        }
    }

    pub fn get_book_line_name(&self) -> Option<String> {
        let line = self.get_book_line();
        let current_opening = self.book.get_line(line);

        // Return current opening if available, otherwise return last known opening
        current_opening.or_else(|| self.state.last_known_opening.clone())
    }

    pub fn last_move(&self) -> Option<ChessMove> {
        self.state.move_history.last().map(|e| e.chess_move.clone())
    }

    pub fn move_history(&self) -> &[MoveHistoryEntry] {
        &self.state.move_history
    }

    pub fn opening_deviation_move(&self) -> Option<usize> {
        self.state.opening_deviation_move
    }

    /// Returns the flag that stops the search. Set it from another thread to stop a search early.
    /// The search clears the flag when it ends. If the flag is set when no search runs, the next
    /// search stops at once.
    pub fn search_stop_flag(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        self.search_context.stop_flag()
    }

    /// Makes a move without the opening book check, and records its UCI notation in the move
    /// history.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::BoardError` if the move cannot be applied to the board.
    pub fn apply_chess_move(&mut self, chess_move: ChessMove) -> Result<(), EngineError> {
        chess_move
            .apply(&mut self.state.board)
            .map_err(|error| EngineError::BoardError { error })?;

        let notation = chess_move.to_uci();
        self.finish_move(chess_move, notation, None);
        Ok(())
    }

    /// Makes a move, and records its notation and score in the move history.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::BoardError` if the move cannot be applied to the board.
    fn commit(
        &mut self,
        chess_move: ChessMove,
        notation: String,
        score: Option<i16>,
    ) -> Result<(), EngineError> {
        // Check if this move deviates from the opening book
        if self.state.opening_deviation_move.is_none() {
            // Save the current opening name before checking deviation
            let current_line = self.get_book_line();
            if let Some(opening_name) = self.book.get_line(current_line) {
                self.state.last_known_opening = Some(opening_name);
            }

            let next_moves = self.book.get_next_moves(self.get_book_line());
            let book_move = BookMove::new(chess_move.from_square(), chess_move.to_square());
            let is_in_book = next_moves.iter().any(|(mv, _)| *mv == book_move);

            if !is_in_book {
                self.state.opening_deviation_move = Some(self.state.move_history.len() + 1);
            }
        }

        chess_move
            .apply(&mut self.state.board)
            .map_err(|error| EngineError::BoardError { error })?;

        self.finish_move(chess_move, notation, score);
        Ok(())
    }

    /// Finishes a move that is on the board: records it in the move history, gives the turn to
    /// the other side, and records the new position hash for repetition detection.
    fn finish_move(&mut self, chess_move: ChessMove, notation: String, score: Option<i16>) {
        self.state.move_history.push(MoveHistoryEntry {
            chess_move,
            notation,
            score,
        });
        self.state.board.toggle_turn();
        self.state
            .position_hashes
            .push(self.state.board.current_position_hash());
    }

    // Private helper methods

    /// Makes the first legal move that `matches` accepts. `matches` gets each legal move and its
    /// algebraic notation.
    fn make_legal_move(
        &mut self,
        matches: impl Fn(&ChessMove, &str) -> bool,
    ) -> Result<ChessMove, EngineError> {
        let (chess_move, notation) = self
            .get_valid_moves()
            .into_iter()
            .find(|(m, notation)| matches(m, notation))
            .ok_or(EngineError::InvalidMove)?;
        self.commit(chess_move.clone(), notation, self.state.last_score)?;
        Ok(chess_move)
    }

    /// Makes a move that the book or the search found. The match uses the squares and the
    /// promotion piece, because the found move does not always carry the check flags of the legal
    /// move.
    fn make_found_move(&mut self, found: &ChessMove) -> ChessMove {
        let (from, to) = (found.from_square(), found.to_square());
        let promotion = promotion_piece(found);
        self.make_legal_move(|m, _| moves_between(m, from, to, promotion))
            .expect("the engine should find only legal moves that it can apply")
    }

    fn get_book_move(&mut self) -> Option<ChessMove> {
        if !self.use_book {
            return None;
        }
        let current_turn = self.state.board.turn();
        let line = self.get_book_line();
        let candidate_moves = self.book.get_next_moves(line);

        if candidate_moves.is_empty() {
            return None;
        }

        // Pick random book move
        let (book_move, _) = &candidate_moves[fastrand::usize(..candidate_moves.len())];
        let from_square = book_move.from_square();
        let to_square = book_move.to_square();

        let candidates = self
            .move_generator
            .generate_moves(&mut self.state.board, current_turn);

        candidates
            .into_iter()
            .find(|m| m.from_square() == from_square && m.to_square() == to_square)
    }

    /// Returns the best move that the engine finds in `time_limit`, but does not make it. The
    /// engine uses a book move if one exists.
    ///
    /// # Errors
    ///
    /// Returns `EngineError::SearchError` if the search fails, for example if there are no legal
    /// moves, or if another thread sets the stop flag before the search completes one depth.
    ///
    /// # Panics
    ///
    /// Panics if the search cannot apply or undo a generated move.
    pub fn get_best_move_with_time_limit(
        &mut self,
        time_limit: Duration,
    ) -> Result<ChessMove, EngineError> {
        // Save and restore depth -- time-limited search should be bounded by time,
        // not by an artificially low depth cap.
        let saved_depth = self.search_context.search_depth();
        let max_time_depth = 100;
        if saved_depth < max_time_depth {
            self.search_context.set_depth(max_time_depth);
        }
        self.search_context.set_time_limit(Some(time_limit));

        // Check opening book first (consistent with get_best_move)
        if let Some(chess_move) = self.get_book_move() {
            self.search_context.set_time_limit(None);
            self.search_context.set_depth(saved_depth);
            return Ok(chess_move);
        }

        let result = self.run_search();

        self.search_context.set_time_limit(None);
        self.search_context.set_depth(saved_depth);
        result
    }

    pub fn set_search_depth(&mut self, depth: u8) {
        self.search_context.set_depth(depth);
    }

    pub fn search_depth(&self) -> u8 {
        self.search_context.search_depth()
    }

    /// The score of a draw by repetition, from White's point of view. The engine scores draws as
    /// slightly worse than neutral to prefer playing on: White (maximizer) gets
    /// `-tunable::contempt()`, Black (minimizer) gets `+tunable::contempt()`.
    fn contempt(&self) -> i16 {
        if self.state.board.turn().maximize_score() {
            -(tunable::contempt() as i16) // White searching: draws score slightly negative (bad for White)
        } else {
            tunable::contempt() as i16 // Black searching: draws score slightly positive (bad for Black)
        }
    }

    /// Searches the current position. If the engine has its own thread pool, the search runs in
    /// that pool.
    fn search_in_pool(&mut self) -> Result<ChessMove, SearchError> {
        let contempt = self.contempt();
        let context = &mut self.search_context;
        let board = &mut self.state.board;
        let mut search = || search_best_move_with_contempt(context, board, contempt);
        match &self.thread_pool {
            Some(pool) => pool.install(search),
            None => search(),
        }
    }

    /// Searches the current position and saves the score. If the stop flag is set during the
    /// search, the search returns the best move of the last depth that it completed. The search
    /// clears the stop flag when it ends, not when it starts: another thread can stop a search
    /// that it asked for before the search starts.
    fn run_search(&mut self) -> Result<ChessMove, EngineError> {
        let move_result = self.search_in_pool();
        self.search_context.clear_stop();
        let best_move = move_result.map_err(|err| EngineError::SearchError { error: err })?;
        self.state.last_score = self.search_context.last_score();
        Ok(best_move)
    }

    fn get_book_line(&self) -> Vec<BookMove> {
        self.state
            .move_history
            .iter()
            .map(|entry| {
                BookMove::new(entry.chess_move.from_square(), entry.chess_move.to_square())
            })
            .collect()
    }
}

/// Returns the promotion piece of `chess_move`, or `None` if it is not a pawn promotion.
fn promotion_piece(chess_move: &ChessMove) -> Option<Piece> {
    match chess_move {
        ChessMove::PawnPromotion(promotion) => Some(promotion.promote_to_piece()),
        _ => None,
    }
}

/// Returns true if `chess_move` goes from `from` to `to`. If `promotion` is set, the move must
/// also promote to that piece. If it is `None`, any promotion piece matches.
fn moves_between(
    chess_move: &ChessMove,
    from: Square,
    to: Square,
    promotion: Option<Piece>,
) -> bool {
    chess_move.from_square() == from
        && chess_move.to_square() == to
        && promotion.is_none_or(|piece| promotion_piece(chess_move) == Some(piece))
}

/// Search performance statistics
#[derive(Debug, Clone)]
pub struct SearchStats {
    pub positions_searched: usize,
    /// The configured search depth.
    pub depth: u8,
    /// The deepest iteration that the last search completed.
    pub completed_depth: Option<u8>,
    pub last_score: Option<i16>,
    pub last_search_duration: Option<Duration>,
}

// Tests
#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use common::bitboard::*;

    use super::*;
    use crate::board::castle_rights::CastleRights;
    use crate::board::piece::Piece;
    use crate::chess_move::standard::StandardChessMove;
    use crate::{checkmate_move, chess_position, std_move};

    #[test]
    fn test_find_mate_in_1_white() {
        let mut starting_position = chess_position! {
            .Q......
            ........
            ........
            ........
            ........
            ........
            k.K.....
            ........
        };
        starting_position.set_turn(Color::White);
        starting_position.lose_castle_rights(CastleRights::all());

        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 4,
            starting_position,
        });

        let chess_move = engine.get_best_move().unwrap();
        let valid_checkmates = [
            checkmate_move!(std_move!(B8, B2)),
            checkmate_move!(std_move!(B8, A8)),
            checkmate_move!(std_move!(B8, A7)),
        ];
        assert!(
            valid_checkmates.contains(&chess_move),
            "{chess_move} does not lead to checkmate"
        );
    }

    #[test]
    fn test_completed_depth_equals_fixed_depth() {
        let mut engine = Engine::new();
        engine.set_use_book(false);
        engine.set_search_depth(3);
        engine.get_best_move().unwrap();
        assert_eq!(engine.get_search_stats().completed_depth, Some(3));
    }

    #[test]
    fn test_timed_search_reports_the_depth_it_completed() {
        let mut engine = Engine::new();
        engine.set_use_book(false);
        engine.set_threads(1).unwrap();
        // The time-limited search sets the configured depth to 100. It cannot get there in 50 ms.
        engine
            .get_best_move_with_time_limit(Duration::from_millis(50))
            .unwrap();
        let completed = engine.get_search_stats().completed_depth.unwrap();
        assert!((1..100).contains(&completed), "completed depth {completed}");
    }

    #[test]
    fn test_get_best_move_with_time_limit_returns_valid_move() {
        let mut engine = Engine::new();
        let result = engine.get_best_move_with_time_limit(Duration::from_secs(5));
        assert!(
            result.is_ok(),
            "Time-limited search should return a valid move"
        );
    }

    #[test]
    fn test_get_best_move_with_time_limit_respects_budget() {
        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 20,
            starting_position: Board::default(),
        });
        let start = std::time::Instant::now();
        let _ = engine.get_best_move_with_time_limit(Duration::from_millis(100));
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(500),
            "100ms budget search took {elapsed:?}, expected < 500ms"
        );
    }

    #[test]
    fn test_get_best_move_with_time_limit_finds_obvious_mate() {
        let mut starting_position = chess_position! {
            .Q......
            ........
            ........
            ........
            ........
            ........
            k.K.....
            ........
        };
        starting_position.set_turn(Color::White);
        starting_position.lose_castle_rights(CastleRights::all());

        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 10,
            starting_position,
        });

        let result = engine.get_best_move_with_time_limit(Duration::from_secs(2));
        assert!(result.is_ok(), "Should find mate-in-1 with time limit");
        let chess_move = result.unwrap();
        let valid_checkmates = [
            checkmate_move!(std_move!(B8, B2)),
            checkmate_move!(std_move!(B8, A8)),
            checkmate_move!(std_move!(B8, A7)),
        ];
        assert!(
            valid_checkmates.contains(&chess_move),
            "{chess_move} does not lead to checkmate"
        );
    }

    #[test]
    fn test_stop_flag_set_before_the_search_stops_it() {
        let mut engine = Engine::new();
        engine.set_use_book(false);
        engine.set_search_depth(60);
        engine.search_stop_flag().store(true, Ordering::Relaxed);
        // Without the stop, a 60-ply search would not end during the test.
        let _ = engine.get_best_move();
        assert!(
            !engine.search_stop_flag().load(Ordering::Relaxed),
            "the search clears the flag when it ends"
        );
        engine.set_search_depth(1);
        assert!(engine.get_best_move().is_ok());
    }

    #[test]
    fn test_set_search_depth_changes_depth() {
        let mut engine = Engine::new();
        assert_eq!(engine.get_search_stats().depth, 4);
        engine.set_search_depth(8);
        assert_eq!(engine.get_search_stats().depth, 8);
    }

    #[test]
    fn test_get_best_move_unchanged() {
        let mut engine = Engine::new();
        let result = engine.get_best_move();
        assert!(result.is_ok(), "Default get_best_move should still work");
    }

    #[test]
    fn test_apply_chess_move_updates_history() {
        let mut engine = Engine::new();
        let valid_moves = engine.get_valid_moves();
        let (chess_move, _) = valid_moves.first().unwrap().clone();
        engine.apply_chess_move(chess_move).unwrap();
        assert_eq!(engine.move_history().len(), 1);
    }

    #[test]
    fn test_get_valid_moves_returns_all_legal_moves() {
        let mut engine = Engine::new();
        let moves = engine.get_valid_moves();
        assert_eq!(
            moves.len(),
            20,
            "Starting position should have 20 legal moves"
        );
    }

    #[test]
    fn test_check_game_over_none_at_start() {
        let mut engine = Engine::new();
        assert!(
            engine.check_game_over().is_none(),
            "Starting position should not be game over"
        );
    }

    #[test]
    fn test_check_game_over_detects_checkmate() {
        // Black king on A1, white queen on B2, white king on C3 -- black is checkmated
        let mut position = chess_position! {
            ........
            ........
            ........
            ........
            ........
            ..K.....
            .Q......
            k.......
        };
        position.set_turn(Color::Black);
        position.lose_castle_rights(CastleRights::all());

        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 4,
            starting_position: position,
        });

        let game_over = engine.check_game_over();
        assert!(
            matches!(game_over, Some(GameEnding::Checkmate)),
            "Should detect checkmate, got {game_over:?}"
        );
    }

    #[test]
    fn test_make_move_by_squares_with_promotion() {
        // White pawn on a7 can promote to queen on a8
        let mut position = chess_position! {
            ....k...
            P.......
            ........
            ........
            ........
            ........
            ........
            ....K...
        };
        position.set_turn(Color::White);
        position.lose_castle_rights(CastleRights::all());

        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 1,
            starting_position: position,
        });

        // Promote to queen
        let result = engine.make_move_by_squares_with_promotion(A7, A8, Some(Piece::Queen));
        assert!(result.is_ok(), "Should succeed with queen promotion");
        match result.unwrap() {
            ChessMove::PawnPromotion(_) => {}
            other => panic!("Expected PawnPromotion, got {other:?}"),
        }
    }

    #[test]
    fn test_make_move_by_squares_with_promotion_knight() {
        let mut position = chess_position! {
            ....k...
            P.......
            ........
            ........
            ........
            ........
            ........
            ....K...
        };
        position.set_turn(Color::White);
        position.lose_castle_rights(CastleRights::all());

        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 1,
            starting_position: position,
        });

        // Promote to knight
        let result = engine.make_move_by_squares_with_promotion(A7, A8, Some(Piece::Knight));
        assert!(result.is_ok(), "Should succeed with knight promotion");
    }

    #[test]
    fn test_make_best_move_records_the_promotion_piece_it_played() {
        // c8=Q and c8=R are both checkmate.
        let mut position = chess_position! {
            k.......
            ..P.....
            .K......
            ........
            ........
            ........
            ........
            ........
        };
        position.set_turn(Color::White);
        position.lose_castle_rights(CastleRights::all());

        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 2,
            starting_position: position,
        });
        engine.set_use_book(false);

        let played = engine.make_best_move().unwrap();
        let ChessMove::PawnPromotion(promotion) = &played else {
            panic!("expected a promotion, got {played:?}");
        };
        let piece = promotion.promote_to_piece().to_fen_char(Color::White);
        let notation = &engine.move_history()[0].notation;
        assert!(
            notation.contains(&format!("={piece}")),
            "{notation} should name the piece {piece}"
        );
    }

    /// Both sides can castle, White can capture en passant on d6, and the b7 pawn can promote.
    const RECORD_TEST_FEN: &str = "r3k2r/1P6/8/3pP3/8/8/8/R3K2R w KQkq d6 0 1";
    /// En passant, castling on both sides, and an under-promotion with a capture.
    const RECORD_TEST_MOVES: [&str; 5] = ["e5d6", "e8g8", "e1c1", "g8g7", "b7a8n"];

    fn engine_after_record_test_moves() -> Engine {
        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 1,
            starting_position: RECORD_TEST_FEN.parse().unwrap(),
        });
        for uci in RECORD_TEST_MOVES {
            engine.make_move_uci(uci).unwrap();
        }
        engine
    }

    #[test]
    fn test_record_has_the_start_position_and_the_moves() {
        let record = engine_after_record_test_moves().record();
        assert_eq!(record.start_fen, RECORD_TEST_FEN);
        assert_eq!(record.moves, RECORD_TEST_MOVES);
    }

    #[test]
    fn test_load_record_rebuilds_the_game() {
        let played = engine_after_record_test_moves();
        let mut replayed = Engine::new();
        replayed.load_record(&played.record()).unwrap();

        assert_eq!(replayed.board().to_fen(), played.board().to_fen());
        assert_eq!(replayed.board().turn(), played.board().turn());
        assert_eq!(replayed.position_hashes(), played.position_hashes());
        let notations = |engine: &Engine| -> Vec<String> {
            engine
                .move_history()
                .iter()
                .map(|entry| entry.notation.clone())
                .collect()
        };
        assert_eq!(notations(&replayed), notations(&played));
        assert_eq!(notations(&played)[4], "bxa8=N");
    }

    #[test]
    fn test_load_record_keeps_the_game_on_an_illegal_move() {
        let mut engine = engine_after_record_test_moves();
        let before = engine.board().to_fen();
        let record = GameRecord {
            start_fen: RECORD_TEST_FEN.to_string(),
            moves: vec!["e5d6".to_string(), "e8e1".to_string()],
        };
        assert!(matches!(
            engine.load_record(&record),
            Err(EngineError::InvalidMove)
        ));
        assert_eq!(engine.board().to_fen(), before);
        assert_eq!(engine.record().moves, RECORD_TEST_MOVES);
    }

    #[test]
    fn test_load_record_rejects_bad_fen() {
        let mut engine = Engine::new();
        let record = GameRecord {
            start_fen: "not a fen".to_string(),
            moves: Vec::new(),
        };
        assert!(matches!(
            engine.load_record(&record),
            Err(EngineError::InvalidFen { .. })
        ));
    }

    #[test]
    fn test_make_move_uci_needs_the_promotion_piece() {
        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 1,
            starting_position: RECORD_TEST_FEN.parse().unwrap(),
        });
        assert!(matches!(
            engine.make_move_uci("b7b8"),
            Err(EngineError::InvalidMove)
        ));
        assert!(engine.make_move_uci("b7b8r").is_ok());
    }

    #[test]
    fn test_undo_takes_back_the_last_moves() {
        let mut engine = engine_after_record_test_moves();
        let mut expected = Engine::with_config(EngineConfig {
            search_depth: 1,
            starting_position: RECORD_TEST_FEN.parse().unwrap(),
        });
        for uci in &RECORD_TEST_MOVES[..3] {
            expected.make_move_uci(uci).unwrap();
        }

        assert_eq!(engine.undo(2), 2);
        assert_eq!(engine.board().to_fen(), expected.board().to_fen());
        assert_eq!(engine.board().turn(), Color::Black);
        assert_eq!(engine.position_hashes(), expected.position_hashes());
        assert_eq!(engine.record().moves, RECORD_TEST_MOVES[..3]);
    }

    #[test]
    fn test_undo_stops_at_the_start_position() {
        let mut engine = engine_after_record_test_moves();
        assert_eq!(engine.undo(10), 5);
        assert_eq!(engine.board().to_fen(), RECORD_TEST_FEN);
        assert_eq!(engine.position_hashes().len(), 1);
        assert_eq!(engine.undo(1), 0);
    }

    #[test]
    fn test_undo_keeps_the_scores_of_the_other_moves() {
        let mut engine = Engine::new();
        engine.set_use_book(false);
        engine.set_search_depth(2);
        engine.make_best_move().unwrap();
        let score = engine.move_history()[0].score;
        assert!(score.is_some(), "a searched move has a score");
        engine.make_best_move().unwrap();

        engine.undo(1);
        assert_eq!(engine.move_history()[0].score, score);
        assert_eq!(engine.get_search_stats().last_score, score);
    }

    #[test]
    fn test_undo_restores_the_opening_name() {
        let mut engine = Engine::new();
        for uci in ["e2e4", "e7e5", "g1f3", "b8c6", "f1b5"] {
            engine.make_move_uci(uci).unwrap();
        }
        let opening = engine.get_book_line_name();
        assert_eq!(opening.as_deref(), Some("Ruy Lopez"));

        // h7h6 is not in the book, so the game leaves the book here.
        engine.make_move_uci("h7h6").unwrap();
        assert!(engine.opening_deviation_move().is_some());

        engine.undo(1);
        assert_eq!(engine.get_book_line_name(), opening);
        assert_eq!(engine.opening_deviation_move(), None);
    }

    #[test]
    fn test_new_game_starts_from_the_given_position() {
        let mut engine = engine_after_record_test_moves();
        let start: Board = RECORD_TEST_FEN.parse().unwrap();
        engine.new_game(start);
        assert_eq!(engine.board().to_fen(), RECORD_TEST_FEN);
        assert_eq!(
            engine.record(),
            GameRecord {
                start_fen: RECORD_TEST_FEN.to_string(),
                moves: Vec::new()
            }
        );
        assert_eq!(engine.position_hashes().len(), 1);
    }

    #[test]
    fn test_threefold_repetition_detected() {
        // Simple position where we can repeat moves
        let mut position = chess_position! {
            ....k...
            ........
            ........
            ........
            ........
            ........
            ........
            ....K...
        };
        position.set_turn(Color::White);
        position.lose_castle_rights(CastleRights::all());

        let mut engine = Engine::with_config(EngineConfig {
            search_depth: 1,
            starting_position: position,
        });

        // Move king back and forth: Ke1-d1, Ke8-d8, Kd1-e1, Kd8-e8 (back to start = 2nd
        // occurrence), Ke1-d1, Ke8-d8, Kd1-e1, Kd8-e8 (back to start = 3rd occurrence)
        let moves = [
            (E1, D1),
            (E8, D8),
            (D1, E1),
            (D8, E8), // 2nd occurrence of start
            (E1, D1),
            (E8, D8),
            (D1, E1),
            (D8, E8), // 3rd occurrence of start
        ];
        for (from, to) in &moves {
            engine.make_move_by_squares(*from, *to).unwrap();
        }

        let game_over = engine.check_game_over();
        assert!(
            matches!(game_over, Some(GameEnding::Draw)),
            "Should detect threefold repetition as draw, got {game_over:?}"
        );
    }

    #[test]
    fn test_position_hashes_tracked() {
        let mut engine = Engine::new();
        // Starting position hash is already tracked
        assert_eq!(
            engine.position_hashes().len(),
            1,
            "Should have initial position hash"
        );

        // Make a move
        engine.make_move_by_squares(E2, E4).unwrap();
        assert_eq!(
            engine.board().turn(),
            Color::Black,
            "the move gives the turn to Black"
        );
        assert_eq!(
            engine.position_hashes().len(),
            2,
            "Should have 2 hashes after one move"
        );
    }

    #[test]
    fn test_make_best_move_with_time_limit() {
        let mut engine = Engine::new();
        let result = engine.make_best_move_with_time_limit(Duration::from_secs(1));
        assert!(result.is_ok(), "Should make a move with time limit");
        assert_eq!(
            engine.move_history().len(),
            1,
            "Should have one move in history"
        );
    }

    /// Reproduce desync: queen gives diagonal check but `check_ray` was
    /// computed using rook rays (queen is in both rook and bishop sets).
    /// Nc6 blocks the b5-e8 diagonal but was missing from legal moves.
    #[test]
    fn test_desync_queen_diagonal_check_blocking() {
        let mut engine = Engine::new();
        let moves = [
            "e2e4", "e7e5", "f2f4", "e5f4", "d1h5", "d7d5", "f1e2", "d5e4", "h5b5",
        ];

        for mv in &moves {
            let from = Square::from_algebraic(&mv[0..2]).unwrap();
            let to = Square::from_algebraic(&mv[2..4]).unwrap();
            engine.make_move_by_squares(from, to).unwrap();
        }

        // Qb5 checks Ke8 diagonally. Nc6 blocks the check.
        let result = engine.make_move_by_squares(
            Square::from_algebraic("b8").unwrap(),
            Square::from_algebraic("c6").unwrap(),
        );
        assert!(result.is_ok(), "Nc6 should block diagonal check from Qb5");
    }

    /// Reproduce desync: queen gives diagonal check, bishop blocks on d2.
    #[test]
    fn test_desync_queen_diagonal_check_bishop_blocks() {
        let mut engine = Engine::new();
        let moves = [
            "g1f3", "g8f6", "d2d4", "e7e6", "g2g3", "h7h6", "c2c4", "b8c6", "f1g2", "f6g4", "d1c2",
            "f8b4", "b1c3", "d8f6", "h2h3", "c6d4", "c2e4", "d4f5", "e4c2", "f5d4", "c2d1", "c7c5",
            "h3g4", "b4c3", "b2c3", "d4f3", "e2f3", "f6c3",
        ];

        for mv in &moves {
            let from = Square::from_algebraic(&mv[0..2]).unwrap();
            let to = Square::from_algebraic(&mv[2..4]).unwrap();
            engine.make_move_by_squares(from, to).unwrap();
        }

        // Qc3 checks Ke1 diagonally via c3-d2-e1. Bd2 (c1d2) blocks.
        let result = engine.make_move_by_squares(
            Square::from_algebraic("c1").unwrap(),
            Square::from_algebraic("d2").unwrap(),
        );
        assert!(result.is_ok(), "Bd2 should block diagonal check from Qc3");
    }

    /// Reproduce desync: Qg6 checks Kh7 (adjacent diagonal). Engine should
    /// not allow f6f5 which doesn't resolve the check.
    #[test]
    fn test_desync_adjacent_diagonal_check_no_invalid_moves() {
        let mut engine = Engine::new();
        let moves = [
            "g1f3", "g8f6", "a2a4", "h8g8", "g2g3", "d7d6", "c2c4", "a7a5", "b1c3", "b8c6", "f1g2",
            "d8d7", "h2h3", "e7e6", "d2d4", "e8d8", "b2b3", "d8e7", "e2e4", "c6b4", "d1e2", "d7e8",
            "e1g1", "e8d8", "c1g5", "h7h6", "g5d2", "f6d7", "a1d1", "d7f6", "e4e5", "d6e5", "d2c1",
            "e7e8", "f3e5", "f6d7", "e5d3", "a8b8", "c1b2", "d7f6", "d3b4", "a5b4", "c3b5", "c7c6",
            "b5a7", "d8d7", "a7c8", "d7c8", "g1h1", "e8d8", "d4d5", "c6d5", "c4d5", "d8e8", "d5e6",
            "f7e6", "d1d3", "e8f7", "h1g1", "f6d7", "f1e1", "d7f6", "b2d4", "g8h8", "d4f6", "g7f6",
            "e2h5", "f7g7", "h5g4", "g7f7", "g2f1", "f8e7", "g4e2", "b7b6", "e2h5", "f7f8", "d3e3",
            "e6e5", "h5g6", "e7d8", "e3f3", "c8c7", "e1d1", "h8h7", "g6h5", "b8a8", "f1c4", "b6b5",
            "a4b5", "h7f7", "f3d3", "e5e4", "d3d6", "f8g7", "h3h4", "c7b7", "h5g4", "g7h7", "c4f7",
            "a8a7", "g4g6",
        ];

        for mv in &moves {
            let from = Square::from_algebraic(&mv[0..2]).unwrap();
            let to = Square::from_algebraic(&mv[2..4]).unwrap();
            engine.make_move_by_squares(from, to).unwrap();
        }

        // Qg6 checks Kh7 (adjacent diagonal). f6f5 should be illegal.
        let valid_moves = engine.get_valid_moves();
        let valid_uci: Vec<String> = valid_moves.iter().map(|(m, _)| m.to_uci()).collect();
        assert!(
            !valid_uci.contains(&"f6f5".to_string()),
            "f6f5 should be illegal when king is in check from Qg6. Valid: {valid_uci:?}"
        );
    }
}
