//! Texel tuning of the evaluation weights.
//!
//! The data file has one position on each line: `FEN;result;next_move`. The result is from
//! White's point of view: 1, 0.5, or 0. The next move is the move that the engine played in the
//! game, in UCI notation, or `-`. The tuner uses only quiet positions: the side to move is not in
//! check, and the next move is not a capture or a promotion.
//!
//! The evaluation is linear in its weights (see `evaluate::terms`). For each position the tuner
//! stores the count of each term. It checks that these counts with the current weights give
//! exactly the evaluation of the engine. Then it fits the scale `K` of the logistic function
//! `1 / (1 + 10^(-K * eval / 400))`, and minimizes the mean squared error between that function
//! and the game results with Adam.
//!
//! With a validation file (positions from other games), the tuner measures the error on those
//! positions every `CHECK_EVERY` epochs. It keeps the weights with the smallest validation error,
//! and stops when that error does not improve for `PATIENCE` epochs. So the weights cannot fit
//! the noise of the training games.
//!
//! L2 regularization adds `l2 * (w - w0)^2` to the error for each weight `w` with the starting
//! value `w0`. A weight with few positions (for example, a piece-square entry for a rare square)
//! then stays near its starting value, and a weight with many positions moves where the data puts
//! it.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use common::bitboard::Square;
use rayon::prelude::*;

use crate::board::Board;
use crate::board::piece::Piece;
use crate::evaluate::board_material_score;
use crate::evaluate::evaluation::term_counts;
use crate::evaluate::evaluation_tables::MAX_PHASE;
use crate::evaluate::terms::{MATERIAL, PARAM_COUNT, WEIGHTS, Weight, w, weights_source};
use crate::move_generator::{MoveGenerator, current_player_is_in_check};

/// The validation error is measured after this many epochs.
const CHECK_EVERY: usize = 10;
/// Stop when the validation error does not improve for this many epochs.
const PATIENCE: usize = 100;

/// Weights that the tuner does not change: the king material, which is the same for both sides.
const FROZEN: [usize; 1] = [MATERIAL + Piece::King as usize];

/// A training position: the nonzero term counts, the phase, and the game result.
struct Sample {
    terms: Vec<(u16, i16)>,
    phase: f64,
    result: f64,
}

/// Options for a tuning run.
pub struct TexelOptions {
    /// The number of full passes over the data.
    pub epochs: usize,
    /// The Adam learning rate, in centipawns.
    pub learning_rate: f64,
    /// Use at most this many positions (0 means all).
    pub limit: usize,
    /// Positions from other games, for early stopping.
    pub validation: Option<std::path::PathBuf>,
    /// The L2 regularization strength, toward the starting weights (0 turns it off).
    pub l2: f64,
}

/// Loads the data, tunes the weights, and writes `weights.rs` to `out`.
///
/// # Errors
///
/// Returns an error if the data file cannot be read or has no usable positions, if the term
/// counts do not reproduce the evaluation, or if `out` cannot be written.
pub fn run_texel(data: &Path, out: &Path, options: &TexelOptions) -> Result<()> {
    let samples = load_samples(data, options.limit)?;
    println!("{} quiet positions", samples.len());
    let validation = match &options.validation {
        Some(path) => {
            let validation = load_samples(path, 0)?;
            println!("{} quiet validation positions", validation.len());
            validation
        }
        None => Vec::new(),
    };

    let mut params: Vec<f64> = WEIGHTS
        .iter()
        .flat_map(|x| [f64::from(x.mg), f64::from(x.eg)])
        .collect();
    let k = fit_k(&samples, &params);
    println!(
        "K = {k:.4}, error with the current weights = {:.6}",
        mean_error(&samples, &params, k)
    );

    if !validation.is_empty() {
        println!(
            "validation error with the current weights = {:.6}",
            mean_error(&validation, &params, k)
        );
    }

    adam(&samples, &validation, &mut params, k, options);
    println!(
        "error with the tuned weights = {:.6}",
        mean_error(&samples, &params, k)
    );
    if !validation.is_empty() {
        println!(
            "validation error with the tuned weights = {:.6}",
            mean_error(&validation, &params, k)
        );
    }

    let mut tuned = [w(0, 0); PARAM_COUNT];
    for (i, weight) in tuned.iter_mut().enumerate() {
        *weight = Weight {
            mg: params[2 * i].round() as i16,
            eg: params[2 * i + 1].round() as i16,
        };
    }
    fs::write(out, weights_source(&tuned)).with_context(|| format!("write {}", out.display()))?;
    println!("wrote {}", out.display());
    Ok(())
}

fn load_samples(data: &Path, limit: usize) -> Result<Vec<Sample>> {
    let text = fs::read_to_string(data).with_context(|| format!("read {}", data.display()))?;
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let move_generator = MoveGenerator::default();

    // Keep the first copy of each position.
    let mut seen = HashSet::new();
    let unique: Vec<&str> = lines
        .into_iter()
        .filter(|line| {
            let fen = line.split(';').next().unwrap_or("");
            let key: String = fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ");
            seen.insert(key)
        })
        .collect();

    let mut samples: Vec<Sample> = unique
        .par_iter()
        .filter_map(|line| parse_sample(line, &move_generator).transpose())
        .collect::<Result<_>>()?;
    if limit > 0 && samples.len() > limit {
        samples.truncate(limit);
    }
    if samples.is_empty() {
        bail!("{} has no usable positions", data.display());
    }
    Ok(samples)
}

/// Parses one line. Returns `None` for a position that is not quiet.
fn parse_sample(line: &str, move_generator: &MoveGenerator) -> Result<Option<Sample>> {
    let mut fields = line.split(';');
    let (Some(fen), Some(result)) = (fields.next(), fields.next()) else {
        bail!("bad line: {line}");
    };
    let next_move = fields.next().unwrap_or("-");
    let result: f64 = result
        .trim()
        .parse()
        .with_context(|| format!("bad result: {line}"))?;
    let board: Board = fen
        .parse()
        .map_err(|e| anyhow::anyhow!("bad FEN {fen}: {e:?}"))?;

    if current_player_is_in_check(&board, move_generator) || !is_quiet_move(&board, next_move) {
        return Ok(None);
    }
    // The evaluation scores positions near the 50-move rule as draws.
    if board.halfmove_clock().value() >= 90 {
        return Ok(None);
    }

    let (phase, counts) = term_counts(&board);
    let terms: Vec<(u16, i16)> = counts
        .iter()
        .enumerate()
        .filter(|(_, count)| **count != 0)
        .map(|(i, count)| (i as u16, *count as i16))
        .collect();

    // The counts with the current weights must give the evaluation of the engine.
    let expected = board_material_score(&board);
    let actual = integer_eval(&terms, phase);
    if expected != actual {
        bail!("the term counts give {actual}, but the evaluation is {expected}: {fen}");
    }
    Ok(Some(Sample {
        terms,
        phase: f64::from(phase),
        result,
    }))
}

/// Whether the move (UCI notation) is not a capture and not a promotion.
fn is_quiet_move(board: &Board, uci: &str) -> bool {
    if uci == "-" || uci.len() < 4 {
        return true;
    }
    if uci.len() == 5 {
        return false;
    }
    let (Some(from), Some(to)) = (
        Square::from_algebraic(&uci[0..2]),
        Square::from_algebraic(&uci[2..4]),
    ) else {
        return true;
    };
    let is_pawn = board
        .get(from)
        .is_some_and(|(piece, _)| piece == Piece::Pawn);
    let changes_file = uci.as_bytes()[0] != uci.as_bytes()[2];
    board.get(to).is_none() && !(is_pawn && changes_file)
}

/// The evaluation with the current integer weights, as the engine computes it.
fn integer_eval(terms: &[(u16, i16)], phase: u8) -> i16 {
    let (mut mg, mut eg) = (0i32, 0i32);
    for &(i, count) in terms {
        mg += i32::from(count) * i32::from(WEIGHTS[usize::from(i)].mg);
        eg += i32::from(count) * i32::from(WEIGHTS[usize::from(i)].eg);
    }
    let phase = i32::from(phase);
    let max = i32::from(MAX_PHASE);
    let limit = i32::from(i16::MAX / 4);
    ((mg * phase + eg * (max - phase)) / max).clamp(-limit, limit) as i16
}

/// The evaluation with floating point weights. `params` has the middlegame and endgame weight
/// of each term, one after the other.
fn eval(sample: &Sample, params: &[f64]) -> f64 {
    let (mut mg, mut eg) = (0.0, 0.0);
    for &(i, count) in &sample.terms {
        mg += f64::from(count) * params[2 * usize::from(i)];
        eg += f64::from(count) * params[2 * usize::from(i) + 1];
    }
    let max = f64::from(MAX_PHASE);
    (mg * sample.phase + eg * (max - sample.phase)) / max
}

fn sigmoid(score: f64, k: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(-k * score / 400.0))
}

fn mean_error(samples: &[Sample], params: &[f64], k: f64) -> f64 {
    let total: f64 = samples
        .par_iter()
        .map(|s| (s.result - sigmoid(eval(s, params), k)).powi(2))
        .sum();
    total / samples.len() as f64
}

/// Finds the `K` with the smallest error for the current weights (golden-section search).
fn fit_k(samples: &[Sample], params: &[f64]) -> f64 {
    let ratio = (5f64.sqrt() - 1.0) / 2.0;
    let (mut low, mut high) = (0.05, 3.0);
    for _ in 0..40 {
        let a = high - ratio * (high - low);
        let b = low + ratio * (high - low);
        if mean_error(samples, params, a) < mean_error(samples, params, b) {
            high = b;
        } else {
            low = a;
        }
    }
    (low + high) / 2.0
}

/// The gradient of the mean squared error with respect to each parameter.
fn gradient(samples: &[Sample], params: &[f64], k: f64) -> Vec<f64> {
    let max = f64::from(MAX_PHASE);
    let scale = k * 10f64.ln() / 400.0;
    let mut total = samples
        .par_iter()
        .fold(
            || vec![0.0; params.len()],
            |mut grad, s| {
                let p = sigmoid(eval(s, params), k);
                // d(error)/d(eval) for this sample.
                let d = -2.0 * (s.result - p) * p * (1.0 - p) * scale;
                let mg_part = d * s.phase / max;
                let eg_part = d * (max - s.phase) / max;
                for &(i, count) in &s.terms {
                    grad[2 * usize::from(i)] += mg_part * f64::from(count);
                    grad[2 * usize::from(i) + 1] += eg_part * f64::from(count);
                }
                grad
            },
        )
        .reduce(
            || vec![0.0; params.len()],
            |mut a, b| {
                a.iter_mut().zip(b).for_each(|(x, y)| *x += y);
                a
            },
        );
    let n = samples.len() as f64;
    total.iter_mut().for_each(|g| *g /= n);
    total
}

/// Minimizes the training error with Adam. With validation samples, `params` ends with the
/// weights that had the smallest validation error.
fn adam(
    samples: &[Sample],
    validation: &[Sample],
    params: &mut [f64],
    k: f64,
    options: &TexelOptions,
) {
    let (beta1, beta2, epsilon) = (0.9, 0.999, 1e-8);
    let mut m = vec![0.0; params.len()];
    let mut v = vec![0.0; params.len()];
    let start = params.to_vec();
    let mut best = (mean_error(validation, params, k), 0, params.to_vec());
    for epoch in 1..=options.epochs {
        let mut grad = gradient(samples, params, k);
        for (g, (p, p0)) in grad.iter_mut().zip(params.iter().zip(&start)) {
            *g += 2.0 * options.l2 * (p - p0);
        }
        for i in 0..params.len() {
            if FROZEN.contains(&(i / 2)) {
                continue;
            }
            m[i] = beta1 * m[i] + (1.0 - beta1) * grad[i];
            v[i] = beta2 * v[i] + (1.0 - beta2) * grad[i] * grad[i];
            let m_hat = m[i] / (1.0 - beta1.powi(epoch as i32));
            let v_hat = v[i] / (1.0 - beta2.powi(epoch as i32));
            params[i] -= options.learning_rate * m_hat / (v_hat.sqrt() + epsilon);
        }
        if !validation.is_empty() && epoch % CHECK_EVERY == 0 {
            let error = mean_error(validation, params, k);
            if error < best.0 {
                best = (error, epoch, params.to_vec());
            } else if epoch - best.1 >= PATIENCE {
                println!("epoch {epoch}: no validation gain since epoch {}", best.1);
                break;
            }
        }
        if epoch % 50 == 0 || epoch == options.epochs {
            println!("epoch {epoch}: error {:.6}", mean_error(samples, params, k));
        }
    }
    if !validation.is_empty() {
        println!("best validation error {:.6} at epoch {}", best.0, best.1);
        params.copy_from_slice(&best.2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_integer_eval_matches_engine() {
        let move_generator = MoveGenerator::default();
        for board in crate::move_generator::random_positions(200, 11) {
            let line = format!("{};0.5;-", board.to_fen());
            if let Some(sample) = parse_sample(&line, &move_generator).unwrap() {
                let phase = sample.phase as u8;
                assert_eq!(
                    integer_eval(&sample.terms, phase),
                    board_material_score(&board)
                );
            }
        }
    }

    #[test]
    fn test_gradient_matches_finite_difference() {
        let move_generator = MoveGenerator::default();
        let samples: Vec<Sample> = crate::move_generator::random_positions(50, 3)
            .iter()
            .enumerate()
            .filter_map(|(i, board)| {
                let result = ["1", "0.5", "0"][i % 3];
                parse_sample(&format!("{};{result};-", board.to_fen()), &move_generator).unwrap()
            })
            .collect();
        let params: Vec<f64> = WEIGHTS
            .iter()
            .flat_map(|x| [f64::from(x.mg), f64::from(x.eg)])
            .collect();
        let k = 1.0;
        let grad = gradient(&samples, &params, k);
        // Check a few parameters: knight material (mg) and a pawn PST entry (eg).
        for i in [2 * (MATERIAL + 1), 2 * (MATERIAL + 6 + 28) + 1] {
            let h = 0.5;
            let mut plus = params.clone();
            plus[i] += h;
            let mut minus = params.clone();
            minus[i] -= h;
            let numeric =
                (mean_error(&samples, &plus, k) - mean_error(&samples, &minus, k)) / (2.0 * h);
            assert!(
                (numeric - grad[i]).abs() < 1e-6 + 1e-3 * numeric.abs(),
                "parameter {i}: numeric {numeric}, analytic {}",
                grad[i]
            );
        }
    }
}
