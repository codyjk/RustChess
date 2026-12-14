//! Mate scores.
//!
//! An evaluator gives `MATE_SCORE` (or `-MATE_SCORE`) for a position where the side to move is
//! mated. The search changes it to `MATE_SCORE - ply`, so a shorter mate has a larger score, and
//! all nodes use the same scale. The transposition table stores a mate score as the distance from
//! the node, not from the root, because the same position can occur at different plies.

/// The score of a mate at the root, from the point of view of the winning side.
pub const MATE_SCORE: i16 = i16::MAX / 2;

/// Mate scores are in this distance of `MATE_SCORE`. It is larger than the deepest ply, and
/// smaller than the distance to `i16::MAX`.
const MATE_RANGE: i16 = 1000;

/// Whether the score is a mate score for one of the sides.
#[inline]
#[must_use]
pub(super) fn is_mate_score(score: i16) -> bool {
    (MATE_SCORE - MATE_RANGE..=MATE_SCORE + MATE_RANGE).contains(&score)
        || (-MATE_SCORE - MATE_RANGE..=-MATE_SCORE + MATE_RANGE).contains(&score)
}

/// Changes an evaluator's mate score (at or above `MATE_SCORE` in size) to the score of a mate at
/// `ply`. Other scores do not change.
#[inline]
#[must_use]
pub(super) fn mate_at_ply(score: i16, ply: u8) -> i16 {
    if (MATE_SCORE..=MATE_SCORE + MATE_RANGE).contains(&score) {
        MATE_SCORE - i16::from(ply)
    } else if (-MATE_SCORE - MATE_RANGE..=-MATE_SCORE).contains(&score) {
        -MATE_SCORE + i16::from(ply)
    } else {
        score
    }
}

/// Changes a score at `ply` to the form that the transposition table stores: a mate score
/// becomes relative to the node.
#[inline]
#[must_use]
pub(super) fn to_tt(score: i16, ply: u8) -> i16 {
    if !is_mate_score(score) {
        score
    } else if score > 0 {
        score + i16::from(ply)
    } else {
        score - i16::from(ply)
    }
}

/// Changes a score from the transposition table back to a score at `ply`.
#[inline]
#[must_use]
pub(super) fn from_tt(score: i16, ply: u8) -> i16 {
    if !is_mate_score(score) {
        score
    } else if score > 0 {
        score - i16::from(ply)
    } else {
        score + i16::from(ply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mate_at_ply_prefers_shorter_mates() {
        assert_eq!(mate_at_ply(MATE_SCORE, 3), MATE_SCORE - 3);
        assert_eq!(mate_at_ply(-MATE_SCORE, 3), -MATE_SCORE + 3);
        assert!(mate_at_ply(MATE_SCORE, 2) > mate_at_ply(MATE_SCORE, 4));
        assert_eq!(mate_at_ply(250, 3), 250);
        assert_eq!(mate_at_ply(i16::MAX, 3), i16::MAX);
        assert_eq!(mate_at_ply(i16::MIN, 3), i16::MIN);
    }

    #[test]
    fn test_tt_round_trip() {
        for score in [
            0,
            250,
            -250,
            MATE_SCORE - 7,
            -MATE_SCORE + 7,
            i16::MAX,
            i16::MIN,
        ] {
            for ply in [0, 1, 9, 60] {
                assert_eq!(
                    from_tt(to_tt(score, ply), ply),
                    score,
                    "{score} at ply {ply}"
                );
            }
        }
    }

    #[test]
    fn test_tt_mate_is_relative_to_the_node() {
        // A mate 7 plies from the root, found at ply 4, is a mate in 3 from the node. At ply 2,
        // the same entry gives a mate 5 plies from the root.
        let stored = to_tt(MATE_SCORE - 7, 4);
        assert_eq!(stored, MATE_SCORE - 3);
        assert_eq!(from_tt(stored, 2), MATE_SCORE - 5);
        let stored = to_tt(-MATE_SCORE + 7, 4);
        assert_eq!(from_tt(stored, 2), -MATE_SCORE + 5);
    }
}
