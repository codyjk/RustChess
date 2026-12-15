//! Alpha-beta search algorithm implementation.
//!
//! # Core Algorithm
//!
//! Alpha-beta pruning is an optimization of minimax search that maintains a window [alpha, beta]
//! representing the range of scores that matter. Moves that fall outside this window can be
//! pruned without affecting the final result. The algorithm guarantees finding the same move as
//! minimax but explores fewer nodes.
//!
//! # Optimizations
//!
//! ## Iterative Deepening
//! Searches at increasing depths (`1..target_depth`), using results from shallower searches to
//! improve move ordering at deeper levels. The best move from depth N-1 (stored in the
//! transposition table) is prioritized at depth N, dramatically improving pruning efficiency.
//!
//! ## Transposition Tables
//! Caches position evaluations by Zobrist hash to avoid re-searching identical positions that
//! arise through move transpositions. Stores the score, depth, bound type (exact/upper/lower),
//! and best move for each position.
//!
//! ## Move Ordering
//! Orders moves to maximize alpha-beta cutoffs:
//! 1. PV (Principal Variation) move from transposition table
//! 2. Killer moves (moves that caused cutoffs at the same ply)
//! 3. Remaining moves via incremental selection (`MoveOrderer::pick_next`)
//!
//! Interior nodes use incremental selection (pick-best) instead of a full sort: after
//! placing the PV and killer moves at the front, each subsequent move is selected on
//! demand via `pick_next()`. This avoids O(n log n) sorting of moves that are never
//! searched due to beta cutoffs. Root and quiescence nodes still use full sort.
//!
//! ## Quiescence Search
//! Extends search beyond the nominal depth for tactical moves to avoid the horizon effect
//! where evaluation stops just before a critical sequence. Games opt in by implementing
//! `is_tactical` on their move type to identify which moves should be searched in quiescence.
//!
//! ## Reverse Futility Pruning (RFP)
//! At shallow depths (controlled by `Evaluator::rfp_margin`), if the static evaluation
//! already exceeds the opponent's bound by a depth-dependent margin, the entire subtree is
//! pruned. This avoids generating and searching moves in positions where the side to move
//! is so far ahead that no legal response could change the outcome within the remaining
//! search depth. Disabled when in check or in endgame positions (same safety conditions
//! as null move pruning).
//!
//! ## Futility Pruning
//! The counterpart of RFP that operates per-move rather than per-node. At shallow depths,
//! individual quiet (non-tactical) moves are skipped if the static eval plus the depth
//! margin still cannot reach alpha (for the maximizer) or beta (for the minimizer). The
//! first move is never pruned, and tactical moves (captures, promotions) are always
//! searched. Uses the same margin values as RFP via `Evaluator::rfp_margin`.
//!
//! ## Late Move Reductions (LMR)
//! After the first few moves at each node, later quiet moves are searched at reduced depth
//! under the assumption that well-ordered moves tend to be best. Uses a logarithmic formula
//! `reduction = 1 + ln(depth) * ln(move_count) / 2` that scales reductions with both depth
//! and move index. If the reduced search returns a score that improves on the current bound,
//! a full-depth re-search is performed to verify the result.
//!
//! ## Check Extensions
//! When the current player is in check, search depth is extended by 1 ply. Positions
//! where a player is in check are tactically forcing: cutting search short here risks
//! missing critical forced sequences. The extension is capped at depth 64 to prevent
//! unbounded growth. Uses `Evaluator::is_in_check` to detect check positions.
//!
//! ## Parallel Search
//! Root moves can be searched in parallel using thread-local storage for killer moves to
//! eliminate lock contention.

use std::cmp::{max, min};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use log::debug;
use rayon::prelude::*;
use smallvec::SmallVec;
use thiserror::Error;
#[cfg(feature = "instrumentation")]
use tracing::instrument;

use super::killer_moves::KillerMovesManager;
use super::mate_score::{MATE_SCORE, mate_at_ply};
use super::transposition_table::{BoundType, TranspositionTable};
use super::{Evaluator, GameMove, GameState, MoveCollection, MoveGenerator, MoveOrderer};
use crate::tunable;

#[derive(Error, Debug)]
pub enum SearchError {
    #[error("no available moves")]
    NoAvailableMoves,
    #[error("depth must be at least 1")]
    DepthTooLow,
    #[error("search stopped")]
    Stopped,
}

/// Search configuration parameters.
struct SearchConfig {
    depth: u8,
    parallel: bool,
    time_limit: Option<Duration>,
    start_time: Option<Instant>,
}

impl SearchConfig {
    fn new(depth: u8, parallel: bool) -> Self {
        Self {
            depth,
            parallel,
            time_limit: None,
            start_time: None,
        }
    }

    fn with_time_limit(depth: u8, parallel: bool, time_limit: Duration) -> Self {
        Self {
            depth,
            parallel,
            time_limit: Some(time_limit),
            start_time: None,
        }
    }

    /// Check if we've exceeded the soft time limit (~50% of budget).
    /// Used between depth iterations -- if true, don't start the next depth.
    fn soft_time_exceeded(&self) -> bool {
        if let (Some(limit), Some(start)) = (self.time_limit, self.start_time) {
            start.elapsed() > limit * tunable::soft_time_percent() as u32 / 100
        } else {
            false
        }
    }

    /// Check if we've exceeded the hard time limit (~80% of budget).
    /// Used during search to abort mid-depth.
    fn hard_time_exceeded(&self) -> bool {
        if let (Some(limit), Some(start)) = (self.time_limit, self.start_time) {
            start.elapsed() > limit * tunable::hard_time_percent() as u32 / 100
        } else {
            false
        }
    }
}

/// Statistics collected during search.
struct SearchStats {
    position_count: AtomicUsize,
    quiescence_nodes: AtomicUsize,
    tt_probes: AtomicUsize,
    tt_stores: AtomicUsize,
    tt_probe_misses: AtomicUsize,
    move_gen_calls: AtomicUsize,
    null_move_attempts: AtomicUsize,
    null_move_cutoffs: AtomicUsize,
    rfp_attempts: AtomicUsize,
    rfp_cutoffs: AtomicUsize,
    fp_attempts: AtomicUsize,
    fp_cutoffs: AtomicUsize,
    check_extensions: AtomicUsize,
    last_score: Option<i16>,
    last_depth: Option<u8>,
    last_duration: Option<Duration>,
}

impl SearchStats {
    fn new() -> Self {
        Self {
            position_count: AtomicUsize::new(0),
            quiescence_nodes: AtomicUsize::new(0),
            tt_probes: AtomicUsize::new(0),
            tt_stores: AtomicUsize::new(0),
            tt_probe_misses: AtomicUsize::new(0),
            move_gen_calls: AtomicUsize::new(0),
            null_move_attempts: AtomicUsize::new(0),
            null_move_cutoffs: AtomicUsize::new(0),
            rfp_attempts: AtomicUsize::new(0),
            rfp_cutoffs: AtomicUsize::new(0),
            fp_attempts: AtomicUsize::new(0),
            fp_cutoffs: AtomicUsize::new(0),
            check_extensions: AtomicUsize::new(0),
            last_score: None,
            last_depth: None,
            last_duration: None,
        }
    }

    fn increment(&self) {
        self.position_count.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_quiescence(&self) {
        self.quiescence_nodes.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_tt_probes(&self) {
        self.tt_probes.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_tt_stores(&self) {
        self.tt_stores.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_tt_misses(&self) {
        self.tt_probe_misses.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_move_gen(&self) {
        self.move_gen_calls.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_null_move_attempts(&self) {
        self.null_move_attempts.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_null_move_cutoffs(&self) {
        self.null_move_cutoffs.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_rfp_attempts(&self) {
        self.rfp_attempts.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_rfp_cutoffs(&self) {
        self.rfp_cutoffs.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_fp_attempts(&self) {
        self.fp_attempts.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_fp_cutoffs(&self) {
        self.fp_cutoffs.fetch_add(1, Ordering::Relaxed);
    }

    fn increment_check_extensions(&self) {
        self.check_extensions.fetch_add(1, Ordering::Relaxed);
    }

    fn check_extensions(&self) -> usize {
        self.check_extensions.load(Ordering::Relaxed)
    }

    fn reset(&mut self) {
        self.last_score = None;
        self.last_depth = None;
        self.last_duration = None;
        self.position_count.store(0, Ordering::Relaxed);
        self.quiescence_nodes.store(0, Ordering::Relaxed);
        self.tt_probes.store(0, Ordering::Relaxed);
        self.tt_stores.store(0, Ordering::Relaxed);
        self.tt_probe_misses.store(0, Ordering::Relaxed);
        self.move_gen_calls.store(0, Ordering::Relaxed);
        self.null_move_attempts.store(0, Ordering::Relaxed);
        self.null_move_cutoffs.store(0, Ordering::Relaxed);
        self.rfp_attempts.store(0, Ordering::Relaxed);
        self.rfp_cutoffs.store(0, Ordering::Relaxed);
        self.fp_attempts.store(0, Ordering::Relaxed);
        self.fp_cutoffs.store(0, Ordering::Relaxed);
        self.check_extensions.store(0, Ordering::Relaxed);
    }

    fn record_result(&mut self, score: i16, depth: u8, duration: Duration) {
        self.last_score = Some(score);
        self.last_depth = Some(depth);
        self.last_duration = Some(duration);
    }

    fn count(&self) -> usize {
        self.position_count.load(Ordering::Relaxed)
    }

    fn quiescence_nodes(&self) -> usize {
        self.quiescence_nodes.load(Ordering::Relaxed)
    }

    fn tt_probes(&self) -> usize {
        self.tt_probes.load(Ordering::Relaxed)
    }

    fn tt_stores(&self) -> usize {
        self.tt_stores.load(Ordering::Relaxed)
    }

    fn tt_probe_misses(&self) -> usize {
        self.tt_probe_misses.load(Ordering::Relaxed)
    }

    fn move_gen_calls(&self) -> usize {
        self.move_gen_calls.load(Ordering::Relaxed)
    }

    fn null_move_attempts(&self) -> usize {
        self.null_move_attempts.load(Ordering::Relaxed)
    }

    fn null_move_cutoffs(&self) -> usize {
        self.null_move_cutoffs.load(Ordering::Relaxed)
    }

    fn rfp_attempts(&self) -> usize {
        self.rfp_attempts.load(Ordering::Relaxed)
    }

    fn rfp_cutoffs(&self) -> usize {
        self.rfp_cutoffs.load(Ordering::Relaxed)
    }

    fn fp_attempts(&self) -> usize {
        self.fp_attempts.load(Ordering::Relaxed)
    }

    fn fp_cutoffs(&self) -> usize {
        self.fp_cutoffs.load(Ordering::Relaxed)
    }
}

pub struct SearchContext<M: Clone + Send + Sync + 'static> {
    config: SearchConfig,
    stats: SearchStats,
    transposition_table: TranspositionTable<M>,
    killer_manager: KillerMovesManager,
    stop: Arc<AtomicBool>,
}

impl<M: Clone + Send + Sync + 'static> SearchContext<M> {
    pub fn new(depth: u8) -> Self {
        Self {
            config: SearchConfig::new(depth, true),
            stats: SearchStats::new(),
            transposition_table: TranspositionTable::default(),
            killer_manager: KillerMovesManager::new(depth),
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn with_parallel(depth: u8, parallel: bool) -> Self {
        Self {
            config: SearchConfig::new(depth, parallel),
            stats: SearchStats::new(),
            transposition_table: TranspositionTable::default(),
            killer_manager: KillerMovesManager::new(depth),
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn with_time_limit(max_depth: u8, time_limit: Duration) -> Self {
        Self {
            config: SearchConfig::with_time_limit(max_depth, true, time_limit),
            stats: SearchStats::new(),
            transposition_table: TranspositionTable::default(),
            killer_manager: KillerMovesManager::new(max_depth),
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn set_depth(&mut self, depth: u8) {
        self.config.depth = depth;
        self.killer_manager = KillerMovesManager::new(depth);
    }

    pub fn set_time_limit(&mut self, time_limit: Option<Duration>) {
        self.config.time_limit = time_limit;
    }

    /// Returns a clone of the stop flag Arc for use by a polling thread.
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    /// Check if the search has been asked to stop.
    pub fn should_stop(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Reset the stop flag before starting a new search.
    pub fn clear_stop(&self) {
        self.stop.store(false, Ordering::Relaxed);
    }

    pub fn set_parallel(&mut self, parallel: bool) {
        self.config.parallel = parallel;
    }

    pub fn is_parallel(&self) -> bool {
        self.config.parallel
    }

    pub fn reset_stats(&mut self) {
        self.stats.reset();
        self.transposition_table.clear();
        self.killer_manager.clear();
    }

    /// Reset stats and killers but keep transposition table entries.
    /// Useful for benchmarking multiple positions with shared TT.
    pub fn reset_stats_keep_tt(&mut self) {
        self.stats.reset();
        self.killer_manager.clear();
    }

    /// Replaces the transposition table with an empty table of about `size_mb` megabytes.
    pub fn set_tt_size_mb(&mut self, size_mb: usize) {
        self.transposition_table = TranspositionTable::new(size_mb);
    }

    pub fn store_killer(&self, ply: u8, killer: M) {
        self.killer_manager.store(ply, killer);
    }

    pub fn get_killers(&self, ply: u8) -> [Option<M>; 2] {
        self.killer_manager.get(ply)
    }

    pub fn clear_killers(&mut self) {
        self.killer_manager.clear();
    }

    pub fn searched_position_count(&self) -> usize {
        self.stats.count()
    }

    pub fn search_depth(&self) -> u8 {
        self.config.depth
    }

    pub fn last_score(&self) -> Option<i16> {
        self.stats.last_score
    }

    /// The deepest iteration that the last search completed. A timed search can stop before it
    /// reaches the configured depth.
    pub fn last_completed_depth(&self) -> Option<u8> {
        self.stats.last_depth
    }

    pub fn last_search_duration(&self) -> Option<Duration> {
        self.stats.last_duration
    }

    pub fn tt_hits(&self) -> usize {
        self.transposition_table.hits()
    }

    pub fn tt_depth_rejected(&self) -> usize {
        self.transposition_table.depth_rejected()
    }

    pub fn tt_bound_rejected(&self) -> usize {
        self.transposition_table.bound_rejected()
    }

    pub fn tt_overwrites(&self) -> usize {
        self.transposition_table.overwrites()
    }

    pub fn tt_size(&self) -> usize {
        self.transposition_table.size()
    }

    pub fn tt_probes(&self) -> usize {
        self.stats.tt_probes()
    }

    pub fn move_gen_calls(&self) -> usize {
        self.stats.move_gen_calls()
    }

    pub fn quiescence_nodes(&self) -> usize {
        self.stats.quiescence_nodes()
    }

    pub fn tt_stores(&self) -> usize {
        self.stats.tt_stores()
    }

    pub fn tt_probe_misses(&self) -> usize {
        self.stats.tt_probe_misses()
    }

    pub fn null_move_attempts(&self) -> usize {
        self.stats.null_move_attempts()
    }

    pub fn null_move_cutoffs(&self) -> usize {
        self.stats.null_move_cutoffs()
    }

    pub fn rfp_attempts(&self) -> usize {
        self.stats.rfp_attempts()
    }

    pub fn rfp_cutoffs(&self) -> usize {
        self.stats.rfp_cutoffs()
    }

    pub fn fp_attempts(&self) -> usize {
        self.stats.fp_attempts()
    }

    pub fn fp_cutoffs(&self) -> usize {
        self.stats.fp_cutoffs()
    }

    pub fn check_extension_count(&self) -> usize {
        self.stats.check_extensions()
    }

    fn increment_position_count(&self) {
        self.stats.increment();
    }

    fn increment_quiescence(&self) {
        self.stats.increment_quiescence();
    }

    fn increment_tt_probes(&self) {
        self.stats.increment_tt_probes();
    }

    fn increment_tt_stores(&self) {
        self.stats.increment_tt_stores();
    }

    fn increment_tt_misses(&self) {
        self.stats.increment_tt_misses();
    }

    fn increment_move_gen(&self) {
        self.stats.increment_move_gen();
    }

    fn increment_null_move_attempts(&self) {
        self.stats.increment_null_move_attempts();
    }

    fn increment_null_move_cutoffs(&self) {
        self.stats.increment_null_move_cutoffs();
    }

    fn increment_rfp_attempts(&self) {
        self.stats.increment_rfp_attempts();
    }

    fn increment_rfp_cutoffs(&self) {
        self.stats.increment_rfp_cutoffs();
    }

    fn increment_fp_attempts(&self) {
        self.stats.increment_fp_attempts();
    }

    fn increment_fp_cutoffs(&self) {
        self.stats.increment_fp_cutoffs();
    }

    fn increment_check_extensions(&self) {
        self.stats.increment_check_extensions();
    }
}

/// Applies a move, executes a closure with the new state, then undoes the move.
/// Handles turn toggling automatically.
fn with_move_applied<S, M, F, R>(game_move: &M, state: &mut S, f: F) -> Result<R, SearchError>
where
    S: GameState,
    M: GameMove<State = S>,
    F: FnOnce(&mut S) -> Result<R, SearchError>,
{
    game_move
        .apply(state)
        .expect("move application should succeed in search");
    state.toggle_turn();

    let result = f(state);

    game_move
        .undo(state)
        .expect("move undo should succeed in search");
    state.toggle_turn();

    result
}

/// Updates best score and move if new score is better.
/// Returns true if `best_score` was updated.
fn update_best<M: Clone>(
    score: i16,
    candidate_move: &M,
    maximizing_player: bool,
    best_score: &mut i16,
    best_move: &mut Option<M>,
) -> bool {
    let is_better = if maximizing_player {
        score > *best_score
    } else {
        score < *best_score
    };

    if is_better {
        *best_score = score;
        *best_move = Some(candidate_move.clone());
    }
    is_better
}

/// Reorders moves for better alpha-beta pruning.
///
/// Priority: 1) PV move from transposition table, 2) Killer moves, 3) Other moves.
/// The PV move is placed first if present, followed by killer moves, then remaining moves.
/// Returns the number of moves actually placed at the front (PV + killers found in the list).
fn reorder_moves_with_heuristics<M>(
    moves: &mut [M],
    pv_move: Option<&M>,
    killers: &[Option<M>; 2],
) -> usize
where
    M: PartialEq + Clone,
{
    let mut placed = 0;

    // Move PV to front (highest priority)
    if let Some(pv) = pv_move
        && let Some(pos) = moves.iter().position(|m| m == pv)
    {
        if pos > 0 {
            moves[0..=pos].rotate_right(1);
        }
        placed += 1;
    }

    // Move killers to front after PV
    let killer_start = placed;
    for killer in killers.iter().flatten().rev() {
        if let Some(pos) = moves.iter().position(|m| m == killer) {
            // Only move if beyond insertion point and not the PV move
            if pos > killer_start && Some(killer) != pv_move {
                moves[killer_start..=pos].rotate_right(1);
                placed += 1;
            }
        }
    }

    placed
}

/// Searches for the best move using alpha-beta pruning with iterative deepening.
///
/// This is the main entry point for the search algorithm. It performs iterative deepening,
/// searching at depths 1 through the target depth. Each iteration uses the best move from
/// the previous depth (stored in the transposition table) to improve move ordering.
///
/// Returns the best move found at the target depth.
///
/// # Errors
///
/// Returns `SearchError::DepthTooLow` if the search depth is 0. Returns
/// `SearchError::NoAvailableMoves` if the state has no legal moves, or if the search stops
/// before it completes depth 1.
///
/// # Panics
///
/// Panics if a generated move cannot be applied or undone.
///
/// # Examples
///
/// ```ignore
/// let mut context = SearchContext::new(6);
/// let best_move = alpha_beta_search(
///     &mut context,
///     &mut board,
///     &move_gen,
///     &evaluator,
///     &move_orderer,
/// )?;
/// ```
#[must_use = "search returns the best move found"]
#[cfg_attr(feature = "instrumentation", instrument(skip_all))]
pub fn alpha_beta_search<S, G, E, O>(
    context: &mut SearchContext<G::Move>,
    state: &mut S,
    move_generator: &G,
    evaluator: &E,
    move_orderer: &O,
) -> Result<G::Move, SearchError>
where
    S: GameState,
    G: MoveGenerator<S>,
    G::Move: GameMove<State = S>,
    G::MoveList: Sync,
    E: Evaluator<S>,
    O: MoveOrderer<S, G::Move>,
{
    debug!("alpha-beta search depth: {}", context.search_depth());
    let target_depth = context.search_depth();

    if target_depth < 1 {
        return Err(SearchError::DepthTooLow);
    }

    let start = Instant::now();
    context.config.start_time = Some(start);
    let current_player_is_maximizing = state.is_maximizing_player();
    let mut candidates = move_generator.generate_moves(state);

    if candidates.is_empty() {
        return Err(SearchError::NoAvailableMoves);
    }

    move_orderer.order_moves(candidates.as_mut(), state);

    let hash = state.position_hash();

    // Iterative deepening: search at increasing depths, using previous results for move ordering
    let mut best_move = None;
    let mut best_score = if current_player_is_maximizing {
        i16::MIN
    } else {
        i16::MAX
    };

    let aspiration_window = tunable::aspiration_window() as i16;

    // The deepest iteration that completed. A timed search can stop before `target_depth`.
    let mut completed_depth = 0;

    for depth in 1..=target_depth {
        // Check stop flag at the top of each depth iteration
        if context.should_stop() {
            break;
        }

        // Soft time limit: don't start a new depth if >50% of time budget used.
        // Skip for depth 1 so we always complete at least one iteration.
        if depth > 1 && context.config.soft_time_exceeded() {
            break;
        }

        // Check if we already have an exact result at this depth from TT
        if let (Some(score), Some(ref mv)) =
            context
                .transposition_table
                .probe_with_move(hash, depth, 0, i16::MIN, i16::MAX)
            && candidates.as_ref().iter().any(|c| c == mv)
        {
            debug!("Using transposition table hit at depth {depth}");
            best_move = Some(mv.clone());
            best_score = score;
            completed_depth = depth;
            // Continue to next depth to ensure we search to target_depth
            continue;
        }

        // Reorder moves: prioritize best move from previous iteration
        if let Some(ref prev_best) = best_move
            && let Some(pos) = candidates.as_mut().iter().position(|m| m == prev_best)
            && pos > 0
        {
            candidates.as_mut()[0..=pos].rotate_right(1);
        }

        // Aspiration window: use narrow window around previous score at depth 4+
        let (mut window_alpha, mut window_beta) =
            if depth >= 4 && best_score > -MATE_SCORE + 100 && best_score < MATE_SCORE - 100 {
                (
                    best_score.saturating_sub(aspiration_window),
                    best_score.saturating_add(aspiration_window),
                )
            } else {
                (i16::MIN, i16::MAX)
            };

        let search_result = if context.is_parallel() {
            search_root_parallel(
                context,
                state,
                move_generator,
                evaluator,
                move_orderer,
                &candidates,
                depth,
                current_player_is_maximizing,
                window_alpha,
                window_beta,
            )
        } else {
            search_root_sequential(
                context,
                state,
                move_generator,
                evaluator,
                move_orderer,
                &candidates,
                depth,
                current_player_is_maximizing,
                window_alpha,
                window_beta,
            )
        };

        // On Stopped, break out and return best move from last completed depth
        let (score, move_found) = match search_result {
            Ok(result) => result,
            Err(SearchError::Stopped) => break,
            Err(e) => return Err(e),
        };

        // Progressive aspiration window widening: if score falls outside window,
        // widen progressively (200 -> 800 -> full) instead of jumping to full.
        let (score, move_found) = if score <= window_alpha || score >= window_beta {
            let widenings = [200_i16, 800, i16::MAX];
            let mut result_score = score;
            let mut result_move = move_found;
            for &widen in &widenings {
                if widen == i16::MAX {
                    window_alpha = i16::MIN;
                    window_beta = i16::MAX;
                } else {
                    window_alpha = result_score.saturating_sub(widen);
                    window_beta = result_score.saturating_add(widen);
                }
                let re_search_result = if context.is_parallel() {
                    search_root_parallel(
                        context,
                        state,
                        move_generator,
                        evaluator,
                        move_orderer,
                        &candidates,
                        depth,
                        current_player_is_maximizing,
                        window_alpha,
                        window_beta,
                    )
                } else {
                    search_root_sequential(
                        context,
                        state,
                        move_generator,
                        evaluator,
                        move_orderer,
                        &candidates,
                        depth,
                        current_player_is_maximizing,
                        window_alpha,
                        window_beta,
                    )
                };
                match re_search_result {
                    Ok((s, m)) => {
                        result_score = s;
                        result_move = m;
                        // If score is within the window, we're done
                        if result_score > window_alpha && result_score < window_beta {
                            break;
                        }
                    }
                    Err(SearchError::Stopped) => {
                        result_move = None;
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
            if result_move.is_none() {
                break; // Stopped
            }
            (result_score, result_move)
        } else {
            (score, move_found)
        };

        if let Some(mv) = move_found {
            best_move = Some(mv);
            best_score = score;
            completed_depth = depth;
        }
    }

    let best_move = best_move.ok_or(SearchError::NoAvailableMoves)?;

    // Store the result at the completed depth. The transposition table stays between searches,
    // so an entry at `target_depth` (100 in a timed search) would claim a depth that the search
    // did not reach, and later searches would trust its score at every depth.
    context.increment_tt_stores();
    context.transposition_table.store(
        hash,
        best_score,
        completed_depth,
        0,
        BoundType::Exact,
        Some(best_move.clone()),
    );

    context
        .stats
        .record_result(best_score, completed_depth, start.elapsed());

    Ok(best_move)
}

/// The largest depth of SEE pruning.
const SEE_PRUNING_DEPTH: u8 = 8;
/// A quiet move is pruned if its exchange loses more than this times the depth.
const SEE_QUIET_MARGIN: i32 = 60;
/// A capture is pruned if its exchange loses more than this times the depth squared.
const SEE_CAPTURE_MARGIN: i32 = 25;

#[allow(clippy::too_many_arguments)]
fn search_root_sequential<S, G, E, O, C>(
    context: &SearchContext<G::Move>,
    state: &mut S,
    move_generator: &G,
    evaluator: &E,
    move_orderer: &O,
    candidates: &C,
    depth: u8,
    maximizing_player: bool,
    alpha: i16,
    beta: i16,
) -> Result<(i16, Option<G::Move>), SearchError>
where
    S: GameState,
    G: MoveGenerator<S, MoveList = C>,
    G::Move: GameMove<State = S>,
    C: MoveCollection<G::Move>,
    E: Evaluator<S>,
    O: MoveOrderer<S, G::Move>,
{
    let mut best_score = if maximizing_player {
        i16::MIN
    } else {
        i16::MAX
    };
    let mut best_move = None;
    let mut current_alpha = alpha;
    let mut current_beta = beta;

    for game_move in candidates.as_ref() {
        let score = with_move_applied(game_move, state, |state| {
            alpha_beta_minimax(
                context,
                state,
                move_generator,
                evaluator,
                move_orderer,
                depth - 1,
                0, // ply starts at 0 for root
                current_alpha,
                current_beta,
                !maximizing_player,
                true,
            )
        })?;

        update_best(
            score,
            game_move,
            maximizing_player,
            &mut best_score,
            &mut best_move,
        );

        if maximizing_player {
            current_alpha = max(current_alpha, score);
        } else {
            current_beta = min(current_beta, score);
        }
        if current_beta <= current_alpha {
            break;
        }
    }

    Ok((best_score, best_move))
}

#[allow(clippy::too_many_arguments)]
fn search_root_parallel<S, G, E, O, C>(
    context: &SearchContext<G::Move>,
    state: &S,
    move_generator: &G,
    evaluator: &E,
    move_orderer: &O,
    candidates: &C,
    depth: u8,
    maximizing_player: bool,
    alpha: i16,
    beta: i16,
) -> Result<(i16, Option<G::Move>), SearchError>
where
    S: GameState + Clone,
    G: MoveGenerator<S, MoveList = C> + Sync,
    G::Move: GameMove<State = S>,
    C: MoveCollection<G::Move> + Sync,
    E: Evaluator<S> + Sync,
    O: MoveOrderer<S, G::Move> + Sync,
{
    let results: Vec<_> = candidates
        .as_ref()
        .par_iter()
        .map(|game_move| {
            let mut cloned_state = state.clone();

            let result = with_move_applied(game_move, &mut cloned_state, |state| {
                alpha_beta_minimax(
                    context,
                    state,
                    move_generator,
                    evaluator,
                    move_orderer,
                    depth - 1,
                    0, // ply starts at 0 for root
                    alpha,
                    beta,
                    !maximizing_player,
                    true,
                )
            });

            result.map(|score| (score, game_move.clone()))
        })
        .collect();

    // Check if any thread was stopped
    let mut stopped = false;
    let mut best_score = if maximizing_player {
        i16::MIN
    } else {
        i16::MAX
    };
    let mut best_move = None;

    for result in results {
        match result {
            Ok((score, game_move)) => {
                update_best(
                    score,
                    &game_move,
                    maximizing_player,
                    &mut best_score,
                    &mut best_move,
                );
            }
            Err(SearchError::Stopped) => stopped = true,
            Err(e) => return Err(e),
        }
    }

    if stopped && best_move.is_none() {
        return Err(SearchError::Stopped);
    }

    Ok((best_score, best_move))
}

const MAX_QUIESCENCE_DEPTH: u8 = 8;

/// Quiescence search to avoid the horizon effect.
///
/// Extends the search beyond the nominal depth by only considering tactical moves.
/// This prevents the evaluation from being distorted by stopping the search in the
/// middle of a tactical sequence.
///
/// The search continues until reaching a "quiet" position where no tactical moves
/// are available, or until `MAX_QUIESCENCE_DEPTH` is reached.
///
/// Like `alpha_beta_minimax`, this is a minimax search: all scores and the window are from the
/// point of view of the maximizing player. The maximizing player raises `alpha`, and the
/// minimizing player lowers `beta`. The side to move can "stand pat": it can keep the static
/// evaluation instead of a capture.
///
/// Transposition table entries from this search have depth 0. Thus the main search accepts
/// them only at depth 0, where it calls this search.
///
/// # Parameters
///
/// - `alpha` - Lower bound of search window
/// - `beta` - Upper bound of search window
/// - `maximizing_player` - True if current player wants to maximize score
/// - `qdepth` - Current quiescence depth (limited to `MAX_QUIESCENCE_DEPTH`)
///
/// # Returns
///
/// The evaluation score for this position within the [alpha, beta] window.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(feature = "instrumentation", instrument(skip_all))]
fn quiescence_search<S, G, E, O>(
    context: &SearchContext<G::Move>,
    state: &mut S,
    hash: u64,
    move_generator: &G,
    evaluator: &E,
    move_orderer: &O,
    mut alpha: i16,
    mut beta: i16,
    maximizing_player: bool,
    ply: u8,
    qdepth: u8,
) -> Result<i16, SearchError>
where
    S: GameState,
    G: MoveGenerator<S>,
    G::Move: GameMove<State = S>,
    E: Evaluator<S>,
    O: MoveOrderer<S, G::Move>,
{
    /// The depth of all transposition table entries from the quiescence search.
    const QUIESCENCE_TT_DEPTH: u8 = 0;

    context.increment_position_count();
    context.increment_quiescence();

    // Check the stop flag and hard time limit every 4096 nodes, as the main search does. Most
    // nodes are quiescence nodes, so without this check a large quiescence tree can run past the
    // time limit.
    if context.stats.count() & 0xFFF == 0
        && (context.should_stop() || context.config.hard_time_exceeded())
    {
        return Err(SearchError::Stopped);
    }

    // Probe TT for cached quiescence result
    context.increment_tt_probes();
    let (cutoff_score, _tt_move) =
        context
            .transposition_table
            .probe_with_move(hash, QUIESCENCE_TT_DEPTH, ply, alpha, beta);

    // Track miss
    if cutoff_score.is_none() {
        context.increment_tt_misses();
    }

    // Early return on TT hit
    if let Some(score) = cutoff_score {
        return Ok(score);
    }

    let store = |score: i16, bound: BoundType| {
        context.increment_tt_stores();
        context
            .transposition_table
            .store(hash, score, QUIESCENCE_TT_DEPTH, ply, bound, None);
    };

    // Save the original window for bound type determination
    let original_alpha = alpha;
    let original_beta = beta;

    let stand_pat = mate_at_ply(evaluator.evaluate(state, 0), ply);
    if qdepth >= MAX_QUIESCENCE_DEPTH {
        store(stand_pat, BoundType::Exact);
        return Ok(stand_pat);
    }

    // Stand pat: the side to move can keep the static evaluation, so it is a bound on the score.
    if maximizing_player {
        if stand_pat >= beta {
            store(beta, BoundType::Lower);
            return Ok(beta);
        }
        alpha = max(alpha, stand_pat);
    } else {
        if stand_pat <= alpha {
            store(alpha, BoundType::Upper);
            return Ok(alpha);
        }
        beta = min(beta, stand_pat);
    }

    context.increment_move_gen();
    let candidates = move_generator.generate_tactical_moves(state);
    // Collect tactical moves (generate_tactical_moves may still include non-tactical
    // moves for generic games that don't override the default)
    let mut tactical_moves: SmallVec<[G::Move; 32]> = candidates
        .as_ref()
        .iter()
        .filter(|mv| mv.is_tactical(state))
        .cloned()
        .collect();

    if tactical_moves.is_empty() {
        store(stand_pat, BoundType::Exact);
        return Ok(stand_pat);
    }

    move_orderer.order_moves(&mut tactical_moves, state);

    let mut best_score = stand_pat;

    // Delta pruning: if even the maximum tactical gain cannot reach the window, no capture can
    // change the result. Only apply if max_gain is reasonable (not i16::MAX, which means no
    // pruning).
    let max_gain = evaluator.max_tactical_gain(state);
    if max_gain < i16::MAX {
        let futile = if maximizing_player {
            stand_pat.saturating_add(max_gain) < alpha
        } else {
            stand_pat.saturating_sub(max_gain) > beta
        };
        if futile {
            let bound = if maximizing_player {
                BoundType::Upper
            } else {
                BoundType::Lower
            };
            store(stand_pat, bound);
            return Ok(stand_pat);
        }
    }

    for game_move in &tactical_moves {
        // A capture that loses material cannot raise the score above the stand-pat score.
        if move_orderer.is_losing_capture(game_move, state) {
            continue;
        }
        game_move
            .apply(state)
            .expect("move application should succeed in quiescence");
        state.toggle_turn();

        let child_hash = state.position_hash();
        let score = quiescence_search(
            context,
            state,
            child_hash,
            move_generator,
            evaluator,
            move_orderer,
            alpha,
            beta,
            !maximizing_player,
            ply.saturating_add(1),
            qdepth + 1,
        );

        game_move
            .undo(state)
            .expect("move undo should succeed in quiescence");
        state.toggle_turn();
        let score = score?;

        if maximizing_player {
            if score >= beta {
                store(beta, BoundType::Lower);
                return Ok(beta);
            }
            alpha = max(alpha, score);
            best_score = max(best_score, score);
        } else {
            if score <= alpha {
                store(alpha, BoundType::Upper);
                return Ok(alpha);
            }
            beta = min(beta, score);
            best_score = min(best_score, score);
        }
    }

    // Store result with appropriate bound type. A score that did not get inside the original
    // window is only a bound.
    let bound_type = if best_score <= original_alpha {
        BoundType::Upper
    } else if best_score >= original_beta {
        BoundType::Lower
    } else {
        BoundType::Exact
    };
    store(best_score, bound_type);

    Ok(best_score)
}

/// Core alpha-beta minimax search with pruning.
///
/// Recursively searches the game tree using alpha-beta pruning. The [alpha, beta] window
/// represents the range of scores that matter - moves outside this window can be pruned.
///
/// # Search Optimizations
///
/// - **Check Extensions**: Extends depth by 1 when current player is in check
/// - **Transposition Table Lookup**: Checks for cached results at this position
/// - **Move Ordering**: Prioritizes PV move, killer moves, then other moves
/// - **Quiescence Extension**: Calls `quiescence_search` at depth 0 to avoid horizon effect
///
/// # Parameters
///
/// - `depth` - Remaining search depth (decrements each ply)
/// - `ply` - Current distance from root (increments each ply, used for killer moves)
/// - `alpha` - Lower bound of search window
/// - `beta` - Upper bound of search window
/// - `maximizing_player` - True if current player wants to maximize score
///
/// # Returns
///
/// The evaluation score for this position within the [alpha, beta] window.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(feature = "instrumentation", instrument(skip_all))]
fn alpha_beta_minimax<S, G, E, O>(
    context: &SearchContext<G::Move>,
    state: &mut S,
    move_generator: &G,
    evaluator: &E,
    move_orderer: &O,
    depth: u8,
    ply: u8,
    mut alpha: i16,
    mut beta: i16,
    maximizing_player: bool,
    allow_null_move: bool,
) -> Result<i16, SearchError>
where
    S: GameState,
    G: MoveGenerator<S>,
    G::Move: GameMove<State = S>,
    E: Evaluator<S>,
    O: MoveOrderer<S, G::Move>,
{
    context.increment_position_count();

    // Periodically check the stop flag and hard time limit (every 4096 nodes)
    if context.stats.count() & 0xFFF == 0
        && (context.should_stop() || context.config.hard_time_exceeded())
    {
        return Err(SearchError::Stopped);
    }

    // Check extension: when in check, extend search by 1 ply to avoid missing
    // critical tactical sequences at the horizon. Capped by ply distance from
    // root to prevent unbounded growth in perpetual check positions.
    let in_check = evaluator.is_in_check(state);
    let depth = if in_check && ply < 64 {
        context.increment_check_extensions();
        depth + 1
    } else {
        depth
    };

    // Mate distance pruning: if we already know a shorter mate exists, prune.
    {
        let mating_score = MATE_SCORE - i16::from(ply);
        if mating_score < beta {
            beta = mating_score;
            if alpha >= beta {
                return Ok(beta);
            }
        }
        let mated_score = -MATE_SCORE + i16::from(ply);
        if mated_score > alpha {
            alpha = mated_score;
            if alpha >= beta {
                return Ok(alpha);
            }
        }
    }

    let hash = state.position_hash();

    // Repetition draw: the position occurred before in the game or in the search path. A
    // repetition that one side can force is a draw, so one repetition is enough.
    if let Some(rep_score) = evaluator.repetition_score(state) {
        return Ok(rep_score);
    }

    // Probe TT once for both cutoff score and PV move
    context.increment_tt_probes();
    let (cutoff_score, tt_move) = context
        .transposition_table
        .probe_with_move(hash, depth, ply, alpha, beta);

    // Track if we got a TT miss
    if cutoff_score.is_none() && tt_move.is_none() {
        context.increment_tt_misses();
    }

    // Early return if TT allows cutoff
    if let Some(score) = cutoff_score {
        return Ok(score);
    }

    // Internal Iterative Reduction (IIR): when there's no TT move at sufficient
    // depth, reduce depth by 1 to avoid search explosions at untried nodes.
    let depth = if tt_move.is_none() && depth >= 4 {
        depth - 1
    } else {
        depth
    };

    // Being in check implies we should skip speculative pruning (NMP, RFP, FP).
    // Also skip in endgame or other positions where the evaluator says so.
    let skip_speculative_pruning = in_check || evaluator.should_skip_null_move(state);

    // Null Move Pruning: if passing still causes a beta cutoff, prune the subtree.
    // Adaptive reduction: R = nmp_reduction, plus 1 at depth nmp_deep_depth or more.
    if allow_null_move && depth >= 3 && !skip_speculative_pruning {
        let deep = i32::from(depth) >= tunable::nmp_deep_depth();
        let null_move_reduction = (tunable::nmp_reduction() + i32::from(deep)) as u8;
        context.increment_null_move_attempts();
        state.apply_null_move();
        let null_score = alpha_beta_minimax(
            context,
            state,
            move_generator,
            evaluator,
            move_orderer,
            depth.saturating_sub(1 + null_move_reduction),
            ply + 1,
            alpha,
            beta,
            !maximizing_player,
            false,
        )?;
        state.undo_null_move();

        if maximizing_player && null_score >= beta {
            context.increment_null_move_cutoffs();
            return Ok(beta);
        }
        if !maximizing_player && null_score <= alpha {
            context.increment_null_move_cutoffs();
            return Ok(alpha);
        }
    }

    // Compute static eval lazily for RFP and futility pruning at shallow depths.
    // Cached here to avoid redundant evaluation calls.
    let rfp_margin = evaluator.rfp_margin(depth);
    let static_eval = if depth > 0 && !skip_speculative_pruning && rfp_margin.is_some() {
        Some(mate_at_ply(evaluator.evaluate(state, depth), ply))
    } else {
        None
    };

    // Reverse Futility Pruning: if static eval is far above beta (or below alpha),
    // the position is so good that no move will fail to maintain the advantage.
    // Returns the bound (beta/alpha) consistent with NMP convention.
    if let (Some(margin), Some(eval)) = (rfp_margin, static_eval) {
        context.increment_rfp_attempts();
        if maximizing_player && eval.saturating_sub(margin) >= beta {
            context.increment_rfp_cutoffs();
            return Ok(beta);
        }
        if !maximizing_player && eval.saturating_add(margin) <= alpha {
            context.increment_rfp_cutoffs();
            return Ok(alpha);
        }
    }

    // Razoring: at depth 1, if static eval is far below alpha, drop to qsearch.
    // Only when not in check. Conservative margin to avoid missing tactics.
    if !skip_speculative_pruning && depth == 1 {
        let razor_margin = tunable::razor_margin() as i16;
        let eval =
            static_eval.unwrap_or_else(|| mate_at_ply(evaluator.evaluate(state, depth), ply));
        if maximizing_player && eval + razor_margin < alpha {
            return quiescence_search(
                context,
                state,
                hash,
                move_generator,
                evaluator,
                move_orderer,
                alpha,
                beta,
                maximizing_player,
                ply,
                0,
            );
        }
        if !maximizing_player && eval - razor_margin > beta {
            return quiescence_search(
                context,
                state,
                hash,
                move_generator,
                evaluator,
                move_orderer,
                alpha,
                beta,
                maximizing_player,
                ply,
                0,
            );
        }
    }

    if depth == 0 {
        return quiescence_search(
            context,
            state,
            hash,
            move_generator,
            evaluator,
            move_orderer,
            alpha,
            beta,
            maximizing_player,
            ply,
            0,
        );
    }

    context.increment_move_gen();
    let mut candidates = move_generator.generate_moves(state);

    if candidates.is_empty() {
        return Ok(mate_at_ply(evaluator.evaluate(state, depth), ply));
    }

    // Place PV move and killers at the front for best ordering.
    // Remaining moves are ordered incrementally via pick_next() to avoid sorting
    // moves that are never searched due to beta cutoffs.
    let killers = context.get_killers(ply);
    let heuristic_count =
        reorder_moves_with_heuristics(candidates.as_mut(), tt_move.as_ref(), &killers);

    let mut best_move = None;
    let mut best_score = if maximizing_player {
        i16::MIN
    } else {
        i16::MAX
    };
    let original_alpha = alpha;
    let mut move_count = 0;

    // Futility pruning: at shallow depths, skip quiet moves that can't reach the bound.
    // Reuses the same margin and static_eval already computed for RFP above: both use
    // rfp_margin(depth) at the same depth, so whenever do_futility is true, static_eval
    // is guaranteed to already be Some from the RFP computation.
    let futility_margin = evaluator.rfp_margin(depth);
    let do_futility = futility_margin.is_some() && !skip_speculative_pruning;

    // The indexes of the non-tactical moves searched so far, for the history malus at a cutoff.
    let mut searched_quiets: SmallVec<[usize; 32]> = SmallVec::new();
    let moves = candidates.as_mut();
    for i in 0..moves.len() {
        // Incrementally select the best remaining move for positions beyond those
        // already placed by PV/killer heuristics.
        if i >= heuristic_count {
            move_orderer.pick_next(moves, i, state);
        }
        let game_move = &moves[i];
        move_count += 1;
        let is_first_move = move_count == 1;
        let is_tactical = game_move.is_tactical(state);

        let score = if is_first_move {
            // Search first move with full window
            with_move_applied(game_move, state, |state| {
                alpha_beta_minimax(
                    context,
                    state,
                    move_generator,
                    evaluator,
                    move_orderer,
                    depth - 1,
                    ply + 1,
                    alpha,
                    beta,
                    !maximizing_player,
                    true,
                )
            })?
        } else {
            // Late Move Reductions (LMR): Reduce depth for late non-tactical moves

            // Futility pruning: skip quiet moves at shallow depths that can't
            // possibly raise the score to alpha (maximizing) or lower it to
            // beta (minimizing).
            if do_futility
                && !is_tactical
                && let (Some(eval), Some(margin)) = (static_eval, futility_margin)
            {
                context.increment_fp_attempts();
                let dominated = if maximizing_player {
                    eval.saturating_add(margin) <= alpha
                } else {
                    eval.saturating_sub(margin) >= beta
                };
                if dominated {
                    context.increment_fp_cutoffs();
                    continue;
                }
            }

            // Late Move Pruning (LMP): at shallow depths, skip late quiet moves
            // entirely once we've searched enough moves.
            if !in_check
                && !is_tactical
                && let Some(threshold) = evaluator.lmp_threshold(depth)
                && move_count > threshold
            {
                continue;
            }

            // SEE pruning: at low depth, skip moves that lose more material in the exchange on
            // their target square than the depth allows: a quiet move that puts a piece where it
            // is lost, or a capture that loses material.
            if !in_check && depth <= SEE_PRUNING_DEPTH {
                let depth = i32::from(depth);
                let limit = if is_tactical {
                    -SEE_CAPTURE_MARGIN * depth * depth
                } else {
                    -SEE_QUIET_MARGIN * depth
                };
                if move_orderer.exchange_value(game_move, state) < limit {
                    continue;
                }
            }

            let do_lmr = depth >= 3 && move_count > 3 && !is_tactical && !in_check;
            let reduction = if do_lmr {
                // Logarithmic reduction: deeper depths and later moves get larger reductions.
                let r = f64::from(tunable::lmr_base()) / 100.0
                    + f64::from(depth).ln() * (move_count as f64).ln()
                        / (f64::from(tunable::lmr_divisor()) / 100.0);
                // Clamp: at least 1, at most depth-2 (always search at least 1 ply).
                (r.floor() as u8).clamp(1, depth.saturating_sub(2).max(1))
            } else {
                0
            };

            // Try reduced depth search first (if LMR applies)
            let reduced_score = if do_lmr {
                Some(with_move_applied(game_move, state, |state| {
                    alpha_beta_minimax(
                        context,
                        state,
                        move_generator,
                        evaluator,
                        move_orderer,
                        depth - 1 - reduction,
                        ply + 1,
                        if maximizing_player { alpha } else { beta - 1 },
                        if maximizing_player { alpha + 1 } else { beta },
                        !maximizing_player,
                        true,
                    )
                })?)
            } else {
                None
            };

            // PV-Search: Try null window search (skip if LMR confirmed move is uninteresting).
            // For maximizing nodes, "uninteresting" means rs <= alpha (failed low).
            // For minimizing nodes, "uninteresting" means rs >= beta (failed high).
            let null_window_score = if let Some(rs) = reduced_score {
                let move_is_uninteresting = if maximizing_player {
                    rs <= alpha
                } else {
                    rs >= beta
                };
                if move_is_uninteresting {
                    // Reduced search confirmed this move won't improve the bound
                    rs
                } else {
                    // Reduced search suggests the move may be interesting, verify at full depth
                    with_move_applied(game_move, state, |state| {
                        alpha_beta_minimax(
                            context,
                            state,
                            move_generator,
                            evaluator,
                            move_orderer,
                            depth - 1,
                            ply + 1,
                            if maximizing_player { alpha } else { beta - 1 },
                            if maximizing_player { alpha + 1 } else { beta },
                            !maximizing_player,
                            true,
                        )
                    })?
                }
            } else {
                // No LMR, do regular null window search
                with_move_applied(game_move, state, |state| {
                    alpha_beta_minimax(
                        context,
                        state,
                        move_generator,
                        evaluator,
                        move_orderer,
                        depth - 1,
                        ply + 1,
                        if maximizing_player { alpha } else { beta - 1 },
                        if maximizing_player { alpha + 1 } else { beta },
                        !maximizing_player,
                        true,
                    )
                })?
            };

            // If null window search fails (score is in (alpha, beta)), re-search with full window
            if null_window_score > alpha && null_window_score < beta {
                with_move_applied(game_move, state, |state| {
                    alpha_beta_minimax(
                        context,
                        state,
                        move_generator,
                        evaluator,
                        move_orderer,
                        depth - 1,
                        ply + 1,
                        alpha,
                        beta,
                        !maximizing_player,
                        true,
                    )
                })?
            } else {
                null_window_score
            }
        };

        update_best(
            score,
            game_move,
            maximizing_player,
            &mut best_score,
            &mut best_move,
        );

        if maximizing_player {
            alpha = max(alpha, score);
        } else {
            beta = min(beta, score);
        }

        if beta <= alpha {
            // Beta cutoff - store killer move and notify move orderer
            context.store_killer(ply, game_move.clone());
            move_orderer.record_cutoff(game_move, state, depth);
            if !is_tactical {
                for &j in &searched_quiets {
                    move_orderer.record_quiet_failure(&moves[j], state, depth);
                }
            }
            break;
        }
        if !is_tactical {
            searched_quiets.push(i);
        }
    }

    let bound_type = if best_score <= original_alpha {
        BoundType::Upper
    } else if best_score >= beta {
        BoundType::Lower
    } else {
        BoundType::Exact
    };

    context.increment_tt_stores();
    context
        .transposition_table
        .store(hash, best_score, depth, ply, bound_type, best_move);

    Ok(best_score)
}
