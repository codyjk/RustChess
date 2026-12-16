//! The tunable search constants, with their defaults and ranges.

/// Declares the tunable constants. Each one gets a function with its name that returns the
/// current value.
macro_rules! tunables {
    ($($(#[doc = $doc:literal])* $name:ident: $default:literal, $min:literal..=$max:literal;)*) => {
        /// The name, default, minimum, and maximum of each tunable constant.
        pub const TUNABLES: &[(&str, i32, i32, i32)] =
            &[$((stringify!($name), $default, $min, $max)),*];

        #[cfg(feature = "tune")]
        static VALUES: [std::sync::atomic::AtomicI32; TUNABLES.len()] =
            [$(std::sync::atomic::AtomicI32::new($default)),*];

        tunables!(@functions 0usize; $($(#[doc = $doc])* $name: $default;)*);
    };
    (@functions $index:expr; $(#[doc = $doc:literal])* $name:ident: $default:literal; $($rest:tt)*) => {
        $(#[doc = $doc])*
        #[cfg(not(feature = "tune"))]
        #[inline(always)]
        #[must_use]
        pub const fn $name() -> i32 {
            $default
        }

        $(#[doc = $doc])*
        #[cfg(feature = "tune")]
        #[inline(always)]
        #[must_use]
        pub fn $name() -> i32 {
            VALUES[$index].load(std::sync::atomic::Ordering::Relaxed)
        }

        tunables!(@functions $index + 1; $($rest)*);
    };
    (@functions $index:expr;) => {};
}

tunables! {
    /// Half the width of the first aspiration window, in centipawns.
    aspiration_window: 47, 10..=200;
    /// At depth 1, drop to the quiescence search if the static evaluation is this far below
    /// alpha.
    razor_margin: 281, 100..=800;
    /// The null move reduction is `nmp_reduction`, plus 1 at depth `nmp_deep_depth` or more.
    nmp_reduction: 4, 1..=6;
    /// See `nmp_reduction`.
    nmp_deep_depth: 6, 3..=12;
    /// Late move reduction: `lmr_base / 100 + ln(depth) * ln(move_count) * 100 / lmr_divisor`.
    lmr_base: 116, 0..=200;
    /// See `lmr_base`.
    lmr_divisor: 192, 100..=400;
    /// Reverse futility and futility margins at depths 1, 2, and 3.
    rfp_margin_1: 169, 50..=500;
    /// See `rfp_margin_1`.
    rfp_margin_2: 462, 150..=900;
    /// See `rfp_margin_1`.
    rfp_margin_3: 905, 300..=1500;
    /// Late move pruning: the number of quiet moves to search at depths 1, 2, and 3.
    lmp_moves_1: 10, 2..=12;
    /// See `lmp_moves_1`.
    lmp_moves_2: 8, 3..=20;
    /// See `lmp_moves_1`.
    lmp_moves_3: 15, 5..=30;
    /// The largest depth of SEE pruning.
    ///
    /// At depth `see_pruning_depth` or less, the search skips a quiet move whose exchange loses
    /// more than `see_quiet_margin * depth`, or a capture whose exchange loses more than
    /// `see_capture_margin * depth^2`.
    see_pruning_depth: 8, 3..=12;
    /// See `see_pruning_depth`.
    see_quiet_margin: 60, 20..=200;
    /// See `see_pruning_depth`.
    see_capture_margin: 25, 5..=100;
    /// The time for a move is the remaining time divided by `time_divisor`, plus
    /// `time_increment_percent` of the increment.
    time_divisor: 30, 10..=60;
    /// See `time_divisor`.
    time_increment_percent: 80, 30..=100;
    /// Do not start a new depth after this percentage of the time for the move.
    soft_time_percent: 50, 20..=90;
    /// Stop the search after this percentage of the time for the move.
    hard_time_percent: 80, 50..=100;
    /// The score of a draw by repetition for the side to move, in centipawns (negative of the
    /// contempt).
    contempt: 25, 0..=100;
}

/// Sets a tunable constant by name (not case-sensitive). Returns false if there is no constant
/// with that name.
#[cfg(feature = "tune")]
pub fn set_tunable(name: &str, value: i32) -> bool {
    match TUNABLES
        .iter()
        .position(|(tunable, ..)| tunable.eq_ignore_ascii_case(name))
    {
        Some(index) => {
            let (_, _, min, max) = TUNABLES[index];
            VALUES[index].store(value.clamp(min, max), std::sync::atomic::Ordering::Relaxed);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_defaults_are_in_range() {
        for &(name, default, min, max) in TUNABLES {
            assert!((min..=max).contains(&default), "{name}");
        }
    }

    #[test]
    fn test_functions_return_defaults() {
        assert_eq!(aspiration_window(), 47);
        assert_eq!(contempt(), 25);
    }
}
