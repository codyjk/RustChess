//! Generic transposition table for caching search results.
//!
//! Uses a fixed-size array indexed by hash % capacity with two slots per bucket:
//! one depth-preferred (only replaced by equal or deeper entries) and one always-replace.
//! This bounded-memory design provides much better cache locality than a hash map.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::mate_score::{from_tt, to_tt};

#[derive(Clone)]
pub(super) struct TTEntry<M: Clone> {
    pub key: u32,
    pub score: i16,
    pub depth: u8,
    pub bound_type: BoundType,
    pub best_move: Option<M>,
}

impl<M: Clone> Default for TTEntry<M> {
    fn default() -> Self {
        Self {
            key: 0,
            score: 0,
            depth: 0,
            bound_type: BoundType::Upper,
            best_move: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BoundType {
    Exact,
    Lower,
    Upper,
}

/// A two-slot bucket: slot 0 is depth-preferred, slot 1 is always-replace.
#[derive(Clone)]
struct TTBucket<M: Clone> {
    depth_slot: TTEntry<M>,
    replace_slot: TTEntry<M>,
}

impl<M: Clone> Default for TTBucket<M> {
    fn default() -> Self {
        Self {
            depth_slot: TTEntry::default(),
            replace_slot: TTEntry::default(),
        }
    }
}

/// Default size of the transposition table, in megabytes.
pub const DEFAULT_TT_SIZE_MB: usize = 64;

/// Fixed-size transposition table with bounded memory and O(1) access.
///
/// Uses `UnsafeCell` for lock-free concurrent access, as many chess engines do. The verification
/// key rejects entries from other positions in the same bucket. It cannot detect an entry that a
/// concurrent write tore, because the key and the payload are written together.
///
/// Known issue: in Rust, these unsynchronized reads and writes are a data race, which is
/// undefined behavior. A torn `best_move` can hold an invalid enum value. If `M` owns heap memory,
/// two concurrent stores can free it twice. `make miri` shows the race with
/// `test_tt_concurrent_store_and_probe`. A fix needs atomic or locked entries, and benchmarks.
pub struct TranspositionTable<M: Clone + Send + Sync> {
    // UnsafeCell allows concurrent mutable access without locks. See the known issue above.
    table: Vec<std::cell::UnsafeCell<TTBucket<M>>>,
    capacity: usize,
    hits: AtomicUsize,
    depth_rejected: AtomicUsize,
    bound_rejected: AtomicUsize,
    overwrites: AtomicUsize,
}

// Safety: this is not sound. Concurrent access is a data race (see the known issue on the
// type).
unsafe impl<M: Clone + Send + Sync> Sync for TranspositionTable<M> {}

impl<M: Clone + Send + Sync> Default for TranspositionTable<M> {
    fn default() -> Self {
        Self::new(DEFAULT_TT_SIZE_MB)
    }
}

impl<M: Clone + Send + Sync> TranspositionTable<M> {
    pub fn new(size_mb: usize) -> Self {
        let bucket_size = size_of::<TTBucket<M>>().max(1);
        let num_buckets = (size_mb * 1024 * 1024) / bucket_size;
        // Use power of 2 for fast modulo via bitwise AND
        let capacity = num_buckets.next_power_of_two();

        let mut table = Vec::with_capacity(capacity);
        for _ in 0..capacity {
            table.push(std::cell::UnsafeCell::new(TTBucket::default()));
        }

        Self {
            table,
            capacity,
            hits: AtomicUsize::new(0),
            depth_rejected: AtomicUsize::new(0),
            bound_rejected: AtomicUsize::new(0),
            overwrites: AtomicUsize::new(0),
        }
    }

    #[inline]
    fn index(&self, hash: u64) -> usize {
        (hash as usize) & (self.capacity - 1)
    }

    #[inline]
    fn verification_key(hash: u64) -> u32 {
        // Ensure key is never 0 (reserved for empty entries)
        let key = (hash >> 32) as u32;
        if key == 0 { 1 } else { key }
    }

    /// Stores the result of a search of the node at `ply`. A mate score is stored relative to the
    /// node, so that it is correct at any ply.
    pub fn store(
        &self,
        hash: u64,
        score: i16,
        depth: u8,
        ply: u8,
        bound_type: BoundType,
        best_move: Option<M>,
    ) {
        let idx = self.index(hash);
        let key = Self::verification_key(hash);

        let entry = TTEntry {
            key,
            score: to_tt(score, ply),
            depth,
            bound_type,
            best_move,
        };

        // Not sound: a concurrent store or probe is a data race (see the known issue on the type).
        let bucket = unsafe { &mut *self.table[idx].get() };

        // Depth-preferred slot: only replace if new entry has >= depth
        if depth >= bucket.depth_slot.depth || bucket.depth_slot.key == 0 {
            if bucket.depth_slot.key != 0 {
                self.overwrites.fetch_add(1, Ordering::Relaxed);
            }
            bucket.depth_slot = entry;
        } else {
            // Always-replace slot: always overwrite
            bucket.replace_slot = entry;
        }
    }

    /// Probe TT and return both cutoff score (if applicable) and best move (if exists).
    /// Returns `(Some(score), best_move)` if early cutoff possible, `(None, best_move)`
    /// otherwise.
    /// The node is at `ply`.
    pub fn probe_with_move(
        &self,
        hash: u64,
        depth: u8,
        ply: u8,
        alpha: i16,
        beta: i16,
    ) -> (Option<i16>, Option<M>) {
        let idx = self.index(hash);
        let key = Self::verification_key(hash);

        // Not sound: a concurrent store is a data race (see the known issue on the type).
        let bucket = unsafe { &*self.table[idx].get() };

        // Check depth-preferred slot first (more likely to be useful)
        if bucket.depth_slot.key == key {
            return self.check_entry(&bucket.depth_slot, depth, ply, alpha, beta);
        }

        // Check always-replace slot
        if bucket.replace_slot.key == key {
            return self.check_entry(&bucket.replace_slot, depth, ply, alpha, beta);
        }

        (None, None)
    }

    #[inline]
    fn check_entry(
        &self,
        entry: &TTEntry<M>,
        depth: u8,
        ply: u8,
        alpha: i16,
        beta: i16,
    ) -> (Option<i16>, Option<M>) {
        let best_move = entry.best_move.clone();
        let score = from_tt(entry.score, ply);

        if entry.depth >= depth {
            match entry.bound_type {
                BoundType::Exact => {
                    self.hits.fetch_add(1, Ordering::Relaxed);
                    return (Some(score), best_move);
                }
                BoundType::Lower if score >= beta => {
                    self.hits.fetch_add(1, Ordering::Relaxed);
                    return (Some(beta), best_move);
                }
                BoundType::Upper if score <= alpha => {
                    self.hits.fetch_add(1, Ordering::Relaxed);
                    return (Some(alpha), best_move);
                }
                _ => {
                    self.bound_rejected.fetch_add(1, Ordering::Relaxed);
                }
            }
        } else {
            self.depth_rejected.fetch_add(1, Ordering::Relaxed);
        }

        // Entry exists but doesn't allow cutoff -- return move for ordering
        (None, best_move)
    }

    pub fn clear(&mut self) {
        for cell in &mut self.table {
            *cell.get_mut() = TTBucket::default();
        }
        self.hits.store(0, Ordering::Relaxed);
        self.depth_rejected.store(0, Ordering::Relaxed);
        self.bound_rejected.store(0, Ordering::Relaxed);
        self.overwrites.store(0, Ordering::Relaxed);
    }

    pub fn hits(&self) -> usize {
        self.hits.load(Ordering::Relaxed)
    }

    /// Returns the number of buckets in the table.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn size(&self) -> usize {
        // Count non-empty entries
        let mut count = 0;
        for cell in &self.table {
            let bucket = unsafe { &*cell.get() };
            if bucket.depth_slot.key != 0 {
                count += 1;
            }
            if bucket.replace_slot.key != 0 {
                count += 1;
            }
        }
        count
    }

    pub fn depth_rejected(&self) -> usize {
        self.depth_rejected.load(Ordering::Relaxed)
    }

    pub fn bound_rejected(&self) -> usize {
        self.bound_rejected.load(Ordering::Relaxed)
    }

    pub fn overwrites(&self) -> usize {
        self.overwrites.load(Ordering::Relaxed)
    }
}
