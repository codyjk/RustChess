//! Search constants that SPSA can tune.
//!
//! In a normal build, each constant is a `const fn` that returns its default value, so it costs
//! nothing. With the `tune` feature, each constant is an atomic value, and the UCI protocol shows
//! it as a spin option, so a tuner can change it between games.

mod params;

pub use params::*;
