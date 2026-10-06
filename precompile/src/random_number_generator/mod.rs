//! Random numbers for the Zobrist and magic tables.

/// Generates a random u64. This is needed for both Zobrist tables and magic bitboard generation.
pub fn generate_random_u64() -> u64 {
    fastrand::u64(..)
}
