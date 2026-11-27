#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NativeError {
    #[error("the native metrics library rejected its input")]
    InvalidArgument,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    pub lower: f64,
    pub upper: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BootstrapCi {
    pub mean: f64,
    pub lower: f64,
    pub upper: f64,
}

mod ffi {
    unsafe extern "C" {
        pub fn rsi_wilson_interval(
            successes: u64,
            trials: u64,
            z: f64,
            lower: *mut f64,
            upper: *mut f64,
        ) -> i32;
        pub fn rsi_bootstrap_mean_ci(
            values: *const f64,
            count: usize,
            iterations: u32,
            seed: u64,
            alpha: f64,
            mean: *mut f64,
            lower: *mut f64,
            upper: *mut f64,
        ) -> i32;
        pub fn rsi_levenshtein(a: *const u8, a_len: usize, b: *const u8, b_len: usize) -> usize;
        pub fn rsi_similarity(a: *const u8, a_len: usize, b: *const u8, b_len: usize) -> f64;
        pub fn rsi_pareto_front(
            accuracy: *const f64,
            cost: *const f64,
            count: usize,
            out_indices: *mut usize,
        ) -> usize;
    }
}

fn check(status: i32) -> Result<(), NativeError> {
    if status == 0 {
        Ok(())
    } else {
        Err(NativeError::InvalidArgument)
    }
}

pub fn wilson_interval(successes: u64, trials: u64, z: f64) -> Result<Interval, NativeError> {
    let mut lower = 0.0_f64;
    let mut upper = 0.0_f64;
    let status =
        unsafe { ffi::rsi_wilson_interval(successes, trials, z, &raw mut lower, &raw mut upper) };
    check(status)?;
    Ok(Interval { lower, upper })
}

pub fn bootstrap_mean_ci(
    values: &[f64],
    iterations: u32,
    seed: u64,
    alpha: f64,
) -> Result<BootstrapCi, NativeError> {
    if values.is_empty() {
        return Err(NativeError::InvalidArgument);
    }
    let mut mean = 0.0_f64;
    let mut lower = 0.0_f64;
    let mut upper = 0.0_f64;
    let status = unsafe {
        ffi::rsi_bootstrap_mean_ci(
            values.as_ptr(),
            values.len(),
            iterations,
            seed,
            alpha,
            &raw mut mean,
            &raw mut lower,
            &raw mut upper,
        )
    };
    check(status)?;
    Ok(BootstrapCi { mean, lower, upper })
}

pub fn levenshtein(a: &str, b: &str) -> usize {
    unsafe { ffi::rsi_levenshtein(a.as_ptr(), a.len(), b.as_ptr(), b.len()) }
}

pub fn similarity(a: &str, b: &str) -> f64 {
    unsafe { ffi::rsi_similarity(a.as_ptr(), a.len(), b.as_ptr(), b.len()) }
}

pub fn pareto_front(points: &[(f64, f64)]) -> Vec<usize> {
    let accuracy: Vec<f64> = points.iter().map(|point| point.0).collect();
    let cost: Vec<f64> = points.iter().map(|point| point.1).collect();
    let mut indices = vec![0_usize; points.len()];
    let written = unsafe {
        ffi::rsi_pareto_front(
            accuracy.as_ptr(),
            cost.as_ptr(),
            points.len(),
            indices.as_mut_ptr(),
        )
    };
    indices.truncate(written);
    indices
}

#[cfg(test)]
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn wilson_interval_matches_reference_values() -> Result<(), NativeError> {
        let interval = wilson_interval(9, 12, 1.96)?;
        assert!((interval.lower - 0.4677).abs() < 1e-3);
        assert!((interval.upper - 0.9112).abs() < 1e-3);
        Ok(())
    }

    #[test]
    fn wilson_rejects_invalid_counts() {
        assert_eq!(
            wilson_interval(13, 12, 1.96),
            Err(NativeError::InvalidArgument)
        );
        assert_eq!(
            wilson_interval(0, 0, 1.96),
            Err(NativeError::InvalidArgument)
        );
    }

    #[test]
    fn bootstrap_of_constant_values_collapses() -> Result<(), NativeError> {
        let ci = bootstrap_mean_ci(&[0.5, 0.5, 0.5], 200, 7, 0.05)?;
        assert_eq!(ci.mean, 0.5);
        assert_eq!(ci.lower, 0.5);
        assert_eq!(ci.upper, 0.5);
        Ok(())
    }

    #[test]
    fn bootstrap_is_deterministic_for_a_seed() -> Result<(), NativeError> {
        let values = [0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
        let first = bootstrap_mean_ci(&values, 500, 42, 0.05)?;
        let second = bootstrap_mean_ci(&values, 500, 42, 0.05)?;
        assert_eq!(first, second);
        assert!(first.lower <= first.mean && first.mean <= first.upper);
        Ok(())
    }

    #[test]
    fn bootstrap_rejects_empty_input() {
        assert_eq!(
            bootstrap_mean_ci(&[], 10, 1, 0.05),
            Err(NativeError::InvalidArgument)
        );
    }

    #[test]
    fn levenshtein_counts_edits() {
        assert_eq!(levenshtein("kitten", "sitting"), 3);
        assert_eq!(levenshtein("", "abc"), 3);
        assert_eq!(levenshtein("same", "same"), 0);
    }

    #[test]
    fn similarity_is_normalized() {
        assert_eq!(similarity("", ""), 1.0);
        assert!((similarity("abcd", "abce") - 0.75).abs() < 1e-12);
    }

    #[test]
    fn pareto_front_drops_dominated_points() {
        let points = [(0.9, 10.0), (0.8, 5.0), (0.9, 12.0), (0.7, 1.0)];
        assert_eq!(pareto_front(&points), vec![0, 1, 3]);
    }

    #[test]
    fn pareto_front_of_empty_input_is_empty() {
        assert!(pareto_front(&[]).is_empty());
    }
}
