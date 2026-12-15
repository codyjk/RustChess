//! History heuristic for chess move ordering.
//!
//! Tracks which quiet moves cause beta cutoffs, using this information to improve move ordering.
//! A quiet move that causes a cutoff gets a bonus. The quiet moves searched before it in the same
//! node did not cause a cutoff, so they get the same amount as a malus.
//!
//! Each update uses "gravity": `h += bonus - h * |bonus| / MAX_HISTORY`. A score near the limit
//! moves less, so the scores stay in `-MAX_HISTORY..=MAX_HISTORY`, and old results fade as new
//! ones arrive.

use std::sync::atomic::{AtomicI32, Ordering};

use crate::prelude::*;

const HISTORY_SIZE: usize = 64 * 64; // from_square * 64 + to_square

/// The limit of the history scores.
pub const MAX_HISTORY: i32 = 16384;

/// The largest bonus of one update.
const MAX_BONUS: i32 = 1600;

/// The bonus or malus for a result at `depth`: deeper results count more.
#[inline]
fn bonus(depth: u8) -> i32 {
    let depth = i32::from(depth);
    (32 * depth * depth).min(MAX_BONUS)
}

/// Thread-local history table tracking move success rates.
///
/// Uses atomic operations for thread-safety in parallel search.
pub struct HistoryTable {
    table: Vec<AtomicI32>,
}

impl HistoryTable {
    pub fn new() -> Self {
        Self {
            table: (0..HISTORY_SIZE).map(|_| AtomicI32::new(0)).collect(),
        }
    }

    #[inline]
    fn index(from: Square, to: Square) -> usize {
        (from.index() as usize) * 64 + (to.index() as usize)
    }

    /// Adds `delta` to the score of the move with gravity.
    fn update(&self, from: Square, to: Square, delta: i32) {
        let entry = &self.table[Self::index(from, to)];
        let current = entry.load(Ordering::Relaxed);
        let next = current + delta - current * delta.abs() / MAX_HISTORY;
        entry.store(next, Ordering::Relaxed);
    }

    /// Records that a move from `from` to `to` caused a beta cutoff.
    pub fn record_cutoff(&self, from: Square, to: Square, depth: u8) {
        self.update(from, to, bonus(depth));
    }

    /// Records that a move from `from` to `to` was searched and did not cause a beta cutoff, in a
    /// node where a later quiet move did.
    pub fn record_failure(&self, from: Square, to: Square, depth: u8) {
        self.update(from, to, -bonus(depth));
    }

    /// Returns the history score for a move from `from` to `to`.
    #[inline]
    pub fn score(&self, from: Square, to: Square) -> i32 {
        self.table[Self::index(from, to)].load(Ordering::Relaxed)
    }

    /// Clears all history entries.
    pub fn clear(&self) {
        for entry in &self.table {
            entry.store(0, Ordering::Relaxed);
        }
    }
}

impl Default for HistoryTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_history_recording() {
        let history = HistoryTable::new();
        let from = Square::E2;
        let to = Square::E4;

        assert_eq!(history.score(from, to), 0);

        history.record_cutoff(from, to, 3);
        assert!(history.score(from, to) > 0);

        let score1 = history.score(from, to);
        history.record_cutoff(from, to, 4);
        let score2 = history.score(from, to);
        assert!(score2 > score1);
    }

    #[test]
    fn test_history_failure_lowers_the_score() {
        let history = HistoryTable::new();
        history.record_failure(Square::E2, Square::E4, 3);
        assert!(history.score(Square::E2, Square::E4) < 0);
        history.record_cutoff(Square::E2, Square::E4, 3);
        history.record_cutoff(Square::E2, Square::E4, 3);
        assert!(history.score(Square::E2, Square::E4) > 0);
    }

    #[test]
    fn test_history_stays_in_range() {
        let history = HistoryTable::new();
        for _ in 0..1000 {
            history.record_cutoff(Square::E2, Square::E4, 30);
            history.record_failure(Square::D2, Square::D4, 30);
        }
        let high = history.score(Square::E2, Square::E4);
        let low = history.score(Square::D2, Square::D4);
        assert!(
            (MAX_HISTORY - MAX_BONUS..=MAX_HISTORY).contains(&high),
            "{high}"
        );
        assert!(
            (-MAX_HISTORY..=-MAX_HISTORY + MAX_BONUS).contains(&low),
            "{low}"
        );
    }

    #[test]
    fn test_history_clear() {
        let history = HistoryTable::new();
        let from = Square::E2;
        let to = Square::E4;

        history.record_cutoff(from, to, 3);
        assert!(history.score(from, to) > 0);

        history.clear();
        assert_eq!(history.score(from, to), 0);
    }

    #[test]
    fn test_history_different_moves() {
        let history = HistoryTable::new();

        history.record_cutoff(Square::E2, Square::E4, 3);
        history.record_cutoff(Square::D2, Square::D4, 4);

        assert!(history.score(Square::E2, Square::E4) > 0);
        assert!(history.score(Square::D2, Square::D4) > 0);
        // A cutoff at depth 4 gives a larger bonus than one at depth 3.
        assert!(history.score(Square::D2, Square::D4) > history.score(Square::E2, Square::E4));
    }
}
