//! The game of the web UI, on its own engine thread.
//!
//! One worker thread owns the `Engine`. HTTP handlers send it commands on a channel and wait for
//! the reply. After each change, the worker publishes a `GameState`, so a handler can read the
//! state at once, also while the engine searches.
//!
//! When it is the engine's turn, the worker searches and then makes the move. Two requests can
//! act on a search that runs:
//! - Stop sets the search stop flag. The engine plays the best move that it found so far.
//! - Undo and new game also cancel the search. The worker drops the move of the search and then
//!   does the command.
//!
//! Each request records the state version that it is for, so a late request cannot act on a later
//! search.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{io, thread};

use crate::board::Board;
use crate::board::color::Color;
use crate::chess_move::chess_move::ChessMove;
use crate::game::engine::{Engine, EngineConfig, EngineError};
use crate::game::snapshot::GameSnapshot;
use crate::web::protocol::{
    DebugInfo, EngineSettings, GameState, MoveRequest, MoveSource, NewGameRequest, SearchReport,
    SideChoice, UndoRequest,
};

/// The settings of the web game.
#[derive(Clone)]
pub struct WebConfig {
    /// The search depth of the engine, in plies. `movetime` replaces it if it is set.
    pub depth: u8,
    /// The search time of the engine for each move.
    pub movetime: Option<Duration>,
    /// The side of the player in the first game.
    pub player: SideChoice,
    /// The start position of the first game.
    pub start: Board,
    /// True if the engine uses its opening book.
    pub use_book: bool,
}

/// An error reply to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// The request is not valid, for example an illegal move or a bad FEN.
    BadRequest(String),
    /// The request does not match the game now, for example an old version or the engine's turn.
    Conflict(String),
    /// The engine thread stopped.
    Unavailable,
}

/// A handle to the game. Clones share the same game.
#[derive(Clone)]
pub struct WebSession {
    commands: Sender<Command>,
    shared: Arc<Shared>,
}

/// The data that the handlers and the worker share.
struct Shared {
    published: Mutex<Published>,
    /// Notifies waiters when the worker publishes a new state.
    changed: Condvar,
    /// The stop flag of the engine search.
    stop: Arc<AtomicBool>,
}

/// The last published state, and the requests for the search of that state.
///
/// A handler records the version of the state with each request. The worker uses a request only
/// if it is for the search that runs now, so a late request cannot act on a later search.
struct Published {
    state: GameState,
    /// The version of the state when a handler asked to stop the search.
    stop_version: Option<u64>,
    /// The version of the state when a handler asked to drop the move of the search.
    cancel_version: Option<u64>,
}

type Reply = SyncSender<Result<GameState, ApiError>>;

enum Command {
    Move(MoveRequest, Reply),
    Undo(UndoRequest, Reply),
    NewGame(NewGameRequest, Reply),
}

impl WebSession {
    /// Starts the engine thread with the first game.
    ///
    /// # Errors
    ///
    /// Returns an error if the operating system cannot start the thread.
    pub fn start(config: WebConfig) -> io::Result<Self> {
        let player = config.player.resolve();
        let mut engine = Engine::with_config(EngineConfig {
            search_depth: config.depth,
            starting_position: config.start,
        });
        engine.set_use_book(config.use_book);
        let settings = EngineSettings {
            depth: config.movetime.is_none().then_some(config.depth),
            movetime_ms: config
                .movetime
                .map(|movetime| u64::try_from(movetime.as_millis()).unwrap_or(u64::MAX)),
            book: config.use_book,
            threads: engine.search_threads(),
        };
        let snapshot = GameSnapshot::of(&mut engine);
        // The worker starts to search at once if the engine has the first move.
        let thinking = snapshot.turn != player && snapshot.ending.is_none();
        let debug = debug_info(&mut engine, &settings, None);
        let state = GameState::new(&snapshot, 0, player, thinking, debug);
        let shared = Arc::new(Shared {
            published: Mutex::new(Published {
                state,
                stop_version: None,
                cancel_version: None,
            }),
            changed: Condvar::new(),
            stop: engine.search_stop_flag(),
        });
        let (commands, receiver) = mpsc::channel();
        let worker = Worker {
            engine,
            player,
            player_choice: config.player,
            movetime: config.movetime,
            settings,
            last_search: None,
            shared: Arc::clone(&shared),
            commands: receiver,
        };
        thread::Builder::new()
            .name("web-engine".to_string())
            .spawn(move || worker.run())?;
        Ok(Self { commands, shared })
    }

    /// Returns the current state of the game.
    pub fn state(&self) -> GameState {
        self.shared.lock().state.clone()
    }

    /// Waits until the state satisfies `condition`, for at most `timeout`. Returns the state, or
    /// `None` after the timeout.
    pub fn wait_for(
        &self,
        timeout: Duration,
        condition: impl Fn(&GameState) -> bool,
    ) -> Option<GameState> {
        let guard = self.shared.lock();
        let (guard, result) = self
            .shared
            .changed
            .wait_timeout_while(guard, timeout, |published| !condition(&published.state))
            .unwrap_or_else(PoisonError::into_inner);
        (!result.timed_out()).then(|| guard.state.clone())
    }

    /// Makes a move of the player.
    ///
    /// # Errors
    ///
    /// Returns `BadRequest` for an illegal move, `Conflict` if the version is old or it is not the
    /// player's turn, and `Unavailable` if the engine thread stopped.
    pub fn make_move(&self, request: MoveRequest) -> Result<GameState, ApiError> {
        // During a search, the worker reads no commands. Reply at once.
        if self.state().thinking {
            return Err(conflict("the engine is thinking"));
        }
        self.send(|reply| Command::Move(request, reply))
    }

    /// Takes back the last move of the player and the engine reply after it. If the engine is
    /// thinking, takes back only the move of the player.
    ///
    /// # Errors
    ///
    /// Returns `Conflict` if the version is old, and `Unavailable` if the engine thread stopped.
    pub fn undo(&self, request: UndoRequest) -> Result<GameState, ApiError> {
        self.cancel_search();
        self.send(|reply| Command::Undo(request, reply))
    }

    /// Starts a new game.
    ///
    /// # Errors
    ///
    /// Returns `BadRequest` for a bad FEN, and `Unavailable` if the engine thread stopped.
    pub fn new_game(&self, request: NewGameRequest) -> Result<GameState, ApiError> {
        self.cancel_search();
        self.send(|reply| Command::NewGame(request, reply))
    }

    /// Tells the engine to play the best move that it found so far. Does nothing if the engine is
    /// not thinking. Returns the current state.
    pub fn stop(&self) -> GameState {
        let mut published = self.shared.lock();
        if published.state.thinking {
            published.stop_version = Some(published.state.version);
            self.shared.stop.store(true, Ordering::Relaxed);
        }
        published.state.clone()
    }

    /// Stops the search that runs, and tells the worker to drop its move.
    fn cancel_search(&self) {
        let mut published = self.shared.lock();
        if published.state.thinking {
            published.stop_version = Some(published.state.version);
            published.cancel_version = Some(published.state.version);
            self.shared.stop.store(true, Ordering::Relaxed);
        }
    }

    fn send(&self, command: impl FnOnce(Reply) -> Command) -> Result<GameState, ApiError> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.commands
            .send(command(reply))
            .map_err(|_| ApiError::Unavailable)?;
        receiver.recv().map_err(|_| ApiError::Unavailable)?
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Published> {
        // Each writer replaces whole values, so a poisoned lock does not hold half-written data.
        self.published
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn conflict(message: &str) -> ApiError {
    ApiError::Conflict(message.to_string())
}

/// The engine thread.
struct Worker {
    engine: Engine,
    player: Color,
    /// The side choice of the last new game. A new game without a choice uses it again.
    player_choice: SideChoice,
    movetime: Option<Duration>,
    settings: EngineSettings,
    /// The report of the last engine move in this game.
    last_search: Option<SearchReport>,
    shared: Arc<Shared>,
    commands: Receiver<Command>,
}

/// Collects the debug data of the position in `engine`.
fn debug_info(
    engine: &mut Engine,
    settings: &EngineSettings,
    last_search: Option<SearchReport>,
) -> DebugInfo {
    let turn = engine.board().turn();
    DebugInfo {
        static_eval: engine.get_score(turn),
        position_hash: format!("{:016x}", engine.board().current_position_hash()),
        settings: settings.clone(),
        last_search,
    }
}

impl Worker {
    fn run(mut self) {
        // After a search that made no move, wait for a command before the next search.
        let mut wait = false;
        loop {
            if !wait && self.is_engine_turn() {
                wait = !self.play_engine_move();
                continue;
            }
            wait = false;
            let Ok(command) = self.commands.recv() else {
                return; // Every handle is gone.
            };
            match command {
                Command::Move(request, reply) => {
                    let result = self.player_move(&request);
                    let _ = reply.send(result);
                }
                Command::Undo(request, reply) => {
                    let result = self.undo(&request);
                    let _ = reply.send(result);
                }
                Command::NewGame(request, reply) => {
                    let result = self.new_game(request);
                    let _ = reply.send(result);
                }
            }
        }
    }

    /// True if the engine has the move in a game that did not end.
    fn is_engine_turn(&mut self) -> bool {
        self.engine.board().turn() != self.player && self.engine.check_game_over().is_none()
    }

    /// Searches and makes the engine move. Returns false if it made no move: the search was
    /// cancelled or failed.
    fn play_engine_move(&mut self) -> bool {
        let version = self.publish(true).version;
        {
            // A stop request for an older state must not stop this search.
            let published = self.shared.lock();
            if published.stop_version != Some(version) {
                self.shared.stop.store(false, Ordering::Relaxed);
            }
        }

        let nodes_before = self.engine.get_search_stats().positions_searched;
        let mut result = self.search();
        if self.shared.lock().cancel_version == Some(version) {
            // A command waits on the channel. Do not publish: the command must see the version
            // that its sender saw.
            return false;
        }
        let stopped = self.shared.lock().stop_version == Some(version);
        if result.is_err() && stopped {
            // Stop came before the search completed one depth, so the search has no move. A 1-ply
            // search is fast.
            let depth = self.engine.search_depth();
            self.engine.set_search_depth(1);
            result = self.engine.get_best_move();
            self.engine.set_search_depth(depth);
        }
        match result {
            Ok(best_move) => {
                self.engine
                    .make_move_uci(&best_move.to_uci())
                    .expect("the engine should find only legal moves");
                self.last_search = Some(self.search_report(nodes_before, stopped));
                self.publish(false);
                true
            }
            Err(error) => {
                log::error!("the engine search failed: {error}");
                self.publish(false);
                false
            }
        }
    }

    /// Makes the report of the engine move that the engine just made. `nodes_before` is the node
    /// count before the search: if the count did not change, the move came from the book.
    fn search_report(&self, nodes_before: usize, stopped: bool) -> SearchReport {
        let history = self.engine.move_history();
        let ply = history.len();
        let san = history
            .last()
            .map(|entry| entry.notation.clone())
            .unwrap_or_default();
        let stats = self.engine.get_search_stats();
        let nodes = stats.positions_searched.saturating_sub(nodes_before) as u64;
        if nodes == 0 {
            return SearchReport {
                ply,
                san,
                source: MoveSource::Book,
                stopped,
                completed_depth: None,
                score: None,
                nodes: 0,
                time_ms: 0,
                nodes_per_second: 0,
                tt_fill_permille: 0,
            };
        }
        let time = stats.last_search_duration.unwrap_or_default();
        let (filled, capacity) = self.engine.tt_usage();
        SearchReport {
            ply,
            san,
            source: MoveSource::Search,
            stopped,
            completed_depth: stats.completed_depth,
            score: stats.last_score,
            nodes,
            time_ms: u64::try_from(time.as_millis()).unwrap_or(u64::MAX),
            nodes_per_second: (nodes as f64 / time.as_secs_f64().max(1e-6)) as u64,
            tt_fill_permille: u16::try_from(filled * 1000 / capacity.max(1)).unwrap_or(1000),
        }
    }

    fn search(&mut self) -> Result<ChessMove, EngineError> {
        match self.movetime {
            Some(movetime) => self.engine.get_best_move_with_time_limit(movetime),
            None => self.engine.get_best_move(),
        }
    }

    fn player_move(&mut self, request: &MoveRequest) -> Result<GameState, ApiError> {
        self.check_version(request.version)?;
        if self.engine.check_game_over().is_some() {
            return Err(conflict("the game ended"));
        }
        if self.engine.board().turn() != self.player {
            return Err(conflict("it is not your turn"));
        }
        self.engine
            .make_move_uci(&request.uci)
            .map_err(|_| ApiError::BadRequest(format!("{} is not a legal move", request.uci)))?;
        let thinking = self.is_engine_turn();
        Ok(self.publish(thinking))
    }

    fn undo(&mut self, request: &UndoRequest) -> Result<GameState, ApiError> {
        self.check_version(request.version)?;
        let start: Board = self
            .engine
            .record()
            .start_fen
            .parse()
            .expect("the engine should keep a valid start FEN");
        let first_player_move = if start.turn() == self.player { 0 } else { 1 };
        let moves = self.engine.move_history().len();
        if moves > first_player_move {
            // On the player's turn, the last move is the engine reply: take back 2 moves.
            let plies = if self.engine.board().turn() == self.player {
                2
            } else {
                1
            };
            self.engine.undo(plies.min(moves - first_player_move));
        }
        let thinking = self.is_engine_turn();
        Ok(self.publish(thinking))
    }

    fn new_game(&mut self, request: NewGameRequest) -> Result<GameState, ApiError> {
        let fen = request
            .fen
            .unwrap_or_else(|| self.engine.record().start_fen);
        let start: Board = fen
            .parse()
            .map_err(|error| ApiError::BadRequest(format!("invalid FEN: {error}")))?;
        if let Some(choice) = request.player {
            self.player_choice = choice;
        }
        self.player = self.player_choice.resolve();
        self.engine.new_game(start);
        self.last_search = None;
        let thinking = self.is_engine_turn();
        Ok(self.publish(thinking))
    }

    fn check_version(&self, version: u64) -> Result<(), ApiError> {
        let current = self.shared.lock().state.version;
        if version == current {
            Ok(())
        } else {
            Err(conflict(&format!(
                "the game changed: version {version} is old, the current version is {current}"
            )))
        }
    }

    /// Publishes the state of the game. The version goes up only if the state changed. Returns
    /// the published state.
    fn publish(&mut self, thinking: bool) -> GameState {
        let snapshot = GameSnapshot::of(&mut self.engine);
        let debug = debug_info(&mut self.engine, &self.settings, self.last_search.clone());
        let mut published = self.shared.lock();
        let next = GameState::new(
            &snapshot,
            published.state.version,
            self.player,
            thinking,
            debug,
        );
        if next != published.state {
            published.state = GameState {
                version: published.state.version + 1,
                ..next
            };
            self.shared.changed.notify_all();
        }
        published.state.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::fen::STARTING_POSITION_FEN;
    use crate::web::protocol::{Side, Status};

    /// Long enough for a 1-ply search on a slow CI machine.
    const TIMEOUT: Duration = Duration::from_secs(30);
    /// The engine cannot complete this depth during a test, so the search runs until it is
    /// stopped.
    const ENDLESS_DEPTH: u8 = 60;

    fn start(fen: &str, player: SideChoice, depth: u8) -> WebSession {
        WebSession::start(WebConfig {
            depth,
            movetime: None,
            player,
            start: fen.parse().unwrap(),
            use_book: false,
        })
        .unwrap()
    }

    fn idle(session: &WebSession) -> GameState {
        session
            .wait_for(TIMEOUT, |state| !state.thinking)
            .expect("the engine should finish its move")
    }

    fn play(session: &WebSession, uci: &str) -> Result<GameState, ApiError> {
        let version = session.state().version;
        session.make_move(MoveRequest {
            uci: uci.to_string(),
            version,
        })
    }

    #[test]
    fn test_engine_replies_to_the_player_move() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, 1);
        let state = play(&session, "e2e4").unwrap();
        assert!(state.thinking, "the engine thinks after the player move");
        assert_eq!(state.turn, Side::Black);

        let state = idle(&session);
        assert_eq!(state.history.len(), 2);
        assert_eq!(state.turn, Side::White);
        assert!(
            state.history[1].score.is_some(),
            "a searched move has a score"
        );
    }

    #[test]
    fn test_engine_moves_first_when_the_player_is_black() {
        let session = start(STARTING_POSITION_FEN, SideChoice::Black, 1);
        let state = idle(&session);
        assert_eq!(state.player, Side::Black);
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.turn, Side::Black);
    }

    #[test]
    fn test_old_version_is_a_conflict() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, 1);
        let old = session.state().version;
        play(&session, "e2e4").unwrap();
        idle(&session);
        let result = session.make_move(MoveRequest {
            uci: "d2d4".to_string(),
            version: old,
        });
        assert!(matches!(result, Err(ApiError::Conflict(_))), "{result:?}");
    }

    #[test]
    fn test_illegal_move_is_a_bad_request() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, 1);
        for uci in ["e2e5", "e7e5", "nonsense"] {
            let result = play(&session, uci);
            assert!(
                matches!(result, Err(ApiError::BadRequest(_))),
                "{uci}: {result:?}"
            );
        }
        assert!(session.state().history.is_empty());
    }

    #[test]
    fn test_version_changes_only_when_the_state_changes() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, 1);
        let before = session.state().version;
        let _ = play(&session, "e2e5");
        assert_eq!(session.state().version, before);
        play(&session, "e2e4").unwrap();
        // The player move, then the engine move.
        assert_eq!(idle(&session).version, before + 2);
    }

    #[test]
    fn test_undo_takes_back_the_player_move_and_the_reply() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, 1);
        play(&session, "e2e4").unwrap();
        let state = idle(&session);
        let state = session
            .undo(UndoRequest {
                version: state.version,
            })
            .unwrap();
        assert!(state.history.is_empty());
        assert_eq!(state.fen, STARTING_POSITION_FEN);
        assert!(!state.thinking);
    }

    #[test]
    fn test_undo_without_a_player_move_does_nothing() {
        let session = start(STARTING_POSITION_FEN, SideChoice::Black, 1);
        let state = idle(&session);
        let after = session
            .undo(UndoRequest {
                version: state.version,
            })
            .unwrap();
        assert_eq!(after, state);
    }

    #[test]
    fn test_undo_while_the_engine_thinks() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, ENDLESS_DEPTH);
        let state = play(&session, "e2e4").unwrap();
        assert!(state.thinking);
        let state = session
            .undo(UndoRequest {
                version: state.version,
            })
            .unwrap();
        assert!(state.history.is_empty(), "{:?}", state.history);
        assert!(!state.thinking);
        assert_eq!(state.turn, Side::White);
    }

    #[test]
    fn test_move_while_the_engine_thinks_is_a_conflict_at_once() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, ENDLESS_DEPTH);
        let state = play(&session, "e2e4").unwrap();
        let result = session.make_move(MoveRequest {
            uci: "d2d4".to_string(),
            version: state.version,
        });
        assert!(matches!(result, Err(ApiError::Conflict(_))), "{result:?}");
        session.stop();
        idle(&session);
    }

    #[test]
    fn test_stop_plays_the_best_move_so_far() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, ENDLESS_DEPTH);
        play(&session, "e2e4").unwrap();
        assert!(session.stop().thinking);
        let state = idle(&session);
        assert_eq!(state.history.len(), 2);
        assert_eq!(state.turn, Side::White);
        assert!(state.debug.last_search.unwrap().stopped);
    }

    #[test]
    fn test_debug_reports_the_engine_search() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, 2);
        play(&session, "e2e4").unwrap();
        let state = idle(&session);

        let debug = &state.debug;
        assert_eq!(debug.settings.depth, Some(2));
        assert_eq!(debug.settings.movetime_ms, None);
        assert!(!debug.settings.book);
        assert!(debug.settings.threads >= 1);
        assert_eq!(debug.position_hash.len(), 16);
        assert!(debug.position_hash.chars().all(|c| c.is_ascii_hexdigit()));

        let report = debug.last_search.as_ref().unwrap();
        assert_eq!(report.ply, 2);
        assert_eq!(report.san, state.history[1].played.san);
        assert_eq!(report.source, MoveSource::Search);
        assert!(!report.stopped);
        assert_eq!(report.completed_depth, Some(2));
        assert_eq!(report.score, state.history[1].score);
        assert!(report.nodes > 0);
        assert!(report.tt_fill_permille <= 1000);
    }

    #[test]
    fn test_debug_reports_a_book_move() {
        let session = WebSession::start(WebConfig {
            depth: 2,
            movetime: None,
            player: SideChoice::White,
            start: STARTING_POSITION_FEN.parse().unwrap(),
            use_book: true,
        })
        .unwrap();
        play(&session, "e2e4").unwrap();
        let report = idle(&session).debug.last_search.unwrap();
        assert_eq!(report.source, MoveSource::Book);
        assert_eq!(report.nodes, 0);
        assert_eq!(report.completed_depth, None);
    }

    #[test]
    fn test_new_game_clears_the_search_report() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, 1);
        play(&session, "e2e4").unwrap();
        assert!(idle(&session).debug.last_search.is_some());
        let state = session.new_game(NewGameRequest::default()).unwrap();
        assert_eq!(state.debug.last_search, None);
    }

    #[test]
    fn test_stop_during_the_search() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, ENDLESS_DEPTH);
        play(&session, "e2e4").unwrap();
        // Let the search complete some depths first.
        thread::sleep(Duration::from_millis(300));
        assert!(session.stop().thinking);
        let state = idle(&session);
        assert_eq!(state.history.len(), 2);
    }

    #[test]
    fn test_new_game_from_a_fen_while_the_engine_thinks() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, ENDLESS_DEPTH);
        play(&session, "e2e4").unwrap();
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let state = session
            .new_game(NewGameRequest {
                player: None,
                fen: Some(fen.to_string()),
            })
            .unwrap();
        assert_eq!(state.fen, fen);
        assert_eq!(state.start_fen, fen);
        assert_eq!(state.player, Side::White);
        assert!(state.history.is_empty());
        assert!(!state.thinking);
    }

    #[test]
    fn test_new_game_rejects_a_bad_fen() {
        let session = start(STARTING_POSITION_FEN, SideChoice::White, 1);
        let result = session.new_game(NewGameRequest {
            player: None,
            fen: Some("not a fen".to_string()),
        });
        assert!(matches!(result, Err(ApiError::BadRequest(_))), "{result:?}");
    }

    #[test]
    fn test_new_game_keeps_the_last_start_position() {
        let fen = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";
        let session = start(fen, SideChoice::White, 1);
        play(&session, "e2e4").unwrap();
        idle(&session);
        let state = session.new_game(NewGameRequest::default()).unwrap();
        assert_eq!(state.fen, fen);
    }

    #[test]
    fn test_engine_checkmate_ends_the_game() {
        // After 1. f3 e5, the player (White) plays g4 and the engine mates with Qh4.
        let session = start(
            "rnbqkbnr/pppp1ppp/8/4p3/8/5P2/PPPPP1PP/RNBQKBNR w KQkq - 0 2",
            SideChoice::White,
            2,
        );
        play(&session, "g2g4").unwrap();
        let state = idle(&session);
        assert_eq!(state.status, Status::Checkmate);
        assert_eq!(state.winner, Some(Side::Black));
        assert!(state.legal_moves.is_empty());
        let result = play(&session, "a2a3");
        assert!(matches!(result, Err(ApiError::Conflict(_))), "{result:?}");
    }
}
