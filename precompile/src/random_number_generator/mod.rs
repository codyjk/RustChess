//! Random numbers for the Zobrist and magic tables.

/// Sets the seed of the random number generator of this thread. With the same seed, the same
/// calls give the same numbers.
pub fn seed(seed: u64) {
    fastrand::seed(seed);
}

/// Generates a random u64. This is needed for both Zobrist tables and magic bitboard generation.
pub fn generate_random_u64() -> u64 {
    fastrand::u64(..)
}
