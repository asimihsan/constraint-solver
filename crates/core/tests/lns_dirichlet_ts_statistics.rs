// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Statistical validation for the `dirichlet-ts/v1` sampler.
//!
//! Known-answer vectors prove reproducibility but not distributional fidelity;
//! these tests close that gap: closed-form Dirichlet moments (`E[P_i]` and
//! `Var`), a `rand_distr` gamma marginal oracle, and a same-stream f64 mirror
//! whose arm-selection frequencies must match the fixed-point policy within
//! tolerance.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::expect_used,
    clippy::min_ident_chars,
    clippy::many_single_char_names,
    clippy::float_arithmetic,
    clippy::float_cmp,
    clippy::default_numeric_fallback,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::indexing_slicing,
    clippy::suspicious_operation_groupings,
    clippy::else_if_without_else,
    clippy::missing_const_for_fn,
    clippy::suboptimal_flops,
    clippy::map_with_unused_argument_over_ranges,
    reason = "statistical test oracle uses dense f64 math, short math names, and \
              raw fixed-point-to-f64 casts; fixtures fail loudly with expect"
)]

use constraint_solver_core::{
    DeterministicRng, DirichletClassParam, DirichletSampler, ReproducibleRng, Rng,
    sample_and_select,
};

/// Raw Q64.64 encoding of a positive integer gamma shape `alpha >= 1`.
fn alpha_raw(alpha: i128) -> i128 {
    alpha << 64_u32
}

fn rng(stream: &str) -> DeterministicRng {
    DeterministicRng::with_stream(0x1515_1515_1515_1515, stream)
}

/// Converts raw Q64.64 bits to f64 (test view only).
fn raw_to_f64(raw: i128) -> f64 {
    (raw as f64) / 2.0_f64.powi(64)
}

/// Draws one Dirichlet sample as normalized independent gammas, returning the
/// class proportions as f64 (test-only view of the fixed-point draws).
fn dirichlet_sample(
    sampler: &mut DirichletSampler,
    stream: &mut impl Rng,
    alphas: &[i128],
) -> Vec<f64> {
    let mut raws = Vec::with_capacity(alphas.len());
    let mut total = 0.0_f64;
    for &alpha in alphas {
        let draw = sampler.gamma_raw(stream, alpha).expect("gamma draw");
        let value = raw_to_f64(draw.sample_raw);
        raws.push(value);
        total += value;
    }
    raws.iter().map(|value| value / total).collect()
}

fn mean_var(values: impl Iterator<Item = f64>) -> (f64, f64) {
    let mut count = 0.0_f64;
    let mut sum = 0.0_f64;
    let mut sq = 0.0_f64;
    for value in values {
        count += 1.0;
        sum += value;
        sq += value * value;
    }
    let mean = sum / count;
    (mean, sq / count - mean * mean)
}

#[test]
fn dirichlet_proportions_match_closed_form_moments() {
    let alphas = [alpha_raw(2), alpha_raw(3), alpha_raw(5)];
    let alpha_reals = [2.0_f64, 3.0, 5.0];
    let alpha_zero: f64 = alpha_reals.iter().sum();
    let draws = 40_000_u32;
    let mut sampler = DirichletSampler::new();
    let mut stream = rng("dirichlet-ts/moments");
    let mut sums = [0.0_f64; 3];
    let mut sq_sums = [0.0_f64; 3];
    for _ in 0..draws {
        let proportions = dirichlet_sample(&mut sampler, &mut stream, &alphas);
        for (index, value) in proportions.iter().enumerate() {
            sums[index] += value;
            sq_sums[index] += value * value;
        }
    }
    let n = f64::from(draws);
    for index in 0..3 {
        let mean = sums[index] / n;
        let var = sq_sums[index] / n - mean * mean;
        let expected_mean = alpha_reals[index] / alpha_zero;
        let expected_var = alpha_reals[index] * (alpha_zero - alpha_reals[index])
            / (alpha_zero * alpha_zero * (alpha_zero + 1.0));
        assert!(
            (mean - expected_mean).abs() < 0.01,
            "class {index}: E[P]={mean} vs {expected_mean}"
        );
        assert!(
            (var - expected_var).abs() < 0.01,
            "class {index}: Var[P]={var} vs {expected_var}"
        );
    }
}

#[test]
fn gamma_marginal_moments_match_rand_distr_oracle() {
    use rand_distr::{Distribution as _, Gamma};

    let shape = 4.0_f64;
    let draws = 40_000_u32;

    // Fixed-point sampler mean/variance.
    let mut sampler = DirichletSampler::new();
    let mut stream = rng("dirichlet-ts/gamma-marginal");
    let (fx_mean, fx_var) = mean_var((0..draws).map(|_| {
        raw_to_f64(
            sampler
                .gamma_raw(&mut stream, alpha_raw(4))
                .expect("gamma draw")
                .sample_raw,
        )
    }));

    // rand_distr oracle (Gamma(alpha, 1): mean = var = alpha), driven by an
    // independent seeded stream of the same deterministic RNG.
    let gamma = Gamma::new(shape, 1.0).expect("valid gamma");
    let mut oracle_rng = rng("dirichlet-ts/gamma-oracle");
    let (oracle_mean, oracle_var) = mean_var((0..draws).map(|_| gamma.sample(&mut oracle_rng)));

    assert!(
        (fx_mean - shape).abs() < 0.1,
        "fx mean {fx_mean} vs {shape}"
    );
    assert!((fx_var - shape).abs() < 0.3, "fx var {fx_var} vs {shape}");
    assert!(
        (fx_mean - oracle_mean).abs() < 0.15,
        "fx mean {fx_mean} vs oracle {oracle_mean}"
    );
    assert!(
        (fx_var - oracle_var).abs() < 0.4,
        "fx var {fx_var} vs oracle {oracle_var}"
    );
}

/// f64 mirror of the fixed-point sampler chain, driven by the same seeded
/// stream: canonical uniform, Marsaglia polar normal, Marsaglia-Tsang gamma.
struct F64Mirror {
    cache: Option<f64>,
}

impl F64Mirror {
    const fn new() -> Self {
        Self { cache: None }
    }

    fn uniform(stream: &mut impl Rng) -> f64 {
        loop {
            let word = stream.next_u64();
            if word != 0 {
                return (word as f64) / 2.0_f64.powi(64);
            }
        }
    }

    fn normal(&mut self, stream: &mut impl Rng) -> f64 {
        if let Some(cached) = self.cache.take() {
            return cached;
        }
        loop {
            let x = 2.0 * Self::uniform(stream) - 1.0;
            let y = 2.0 * Self::uniform(stream) - 1.0;
            let s = x * x + y * y;
            if s <= 0.0 || s >= 1.0 {
                continue;
            }
            let root_s = s.sqrt();
            let magnitude = (-2.0 * s.ln()).sqrt();
            self.cache = Some(y / root_s * magnitude);
            return x / root_s * magnitude;
        }
    }

    fn gamma(&mut self, stream: &mut impl Rng, alpha: f64) -> f64 {
        let d = alpha - 1.0 / 3.0;
        let c = 1.0 / (3.0 * d.sqrt());
        loop {
            let x = self.normal(stream);
            let base = 1.0 + c * x;
            if base <= 0.0 {
                continue;
            }
            let v = base * base * base;
            let u = Self::uniform(stream);
            let x2 = x * x;
            if u < 1.0 - 0.0331 * x2 * x2 {
                return d * v;
            }
            if u.ln() < 0.5 * x2 + d * (1.0 - v + v.ln()) {
                return d * v;
            }
        }
    }
}

fn f64_select(arms: &[Vec<(f64, i64)>], stream: &mut impl ReproducibleRng) -> usize {
    let mut mirror = F64Mirror::new();
    let mut best_index = 0_usize;
    let mut best_ratio = f64::NEG_INFINITY;
    let mut tie_count = 0_u64;
    for (index, classes) in arms.iter().enumerate() {
        let mut num = 0.0_f64;
        let mut den = 0.0_f64;
        for &(alpha, utility) in classes {
            let g = mirror.gamma(stream, alpha);
            num += (utility as f64) * g;
            den += g;
        }
        let ratio = num / den;
        if ratio > best_ratio {
            best_ratio = ratio;
            best_index = index;
            tie_count = 1;
        } else if (ratio - best_ratio).abs() < f64::EPSILON {
            tie_count += 1;
            if stream.choose_u64_below(tie_count) == Some(0) {
                best_index = index;
            }
        }
    }
    best_index
}

#[test]
fn selection_frequencies_match_f64_reference_within_tolerance() {
    // Three arms with distinct posterior means; the fixed-point policy and the
    // f64 mirror should pick each arm at statistically indistinguishable rates.
    let fx_arms = vec![
        vec![
            DirichletClassParam {
                alpha_raw: alpha_raw(8),
                utility: 100,
            },
            DirichletClassParam {
                alpha_raw: alpha_raw(2),
                utility: -30,
            },
        ],
        vec![
            DirichletClassParam {
                alpha_raw: alpha_raw(5),
                utility: 100,
            },
            DirichletClassParam {
                alpha_raw: alpha_raw(5),
                utility: -30,
            },
        ],
        vec![
            DirichletClassParam {
                alpha_raw: alpha_raw(2),
                utility: 100,
            },
            DirichletClassParam {
                alpha_raw: alpha_raw(8),
                utility: -30,
            },
        ],
    ];
    let f64_arms = vec![
        vec![(8.0_f64, 100_i64), (2.0, -30)],
        vec![(5.0_f64, 100), (5.0, -30)],
        vec![(2.0_f64, 100), (8.0, -30)],
    ];
    let trials = 30_000_u32;
    let mut fx_counts = [0_u32; 3];
    let mut ref_counts = [0_u32; 3];
    for trial in 0..trials {
        let stream_id = format!("dirichlet-ts/freq/{trial}");
        let mut fx_sampler = DirichletSampler::new();
        let mut fx_stream = rng(&stream_id);
        let fx_choice =
            sample_and_select(&mut fx_sampler, &mut fx_stream, &fx_arms).expect("fx selection");
        fx_counts[fx_choice.selected] += 1;

        let mut ref_stream = rng(&stream_id);
        let ref_choice = f64_select(&f64_arms, &mut ref_stream);
        ref_counts[ref_choice] += 1;
    }
    let n = f64::from(trials);
    for index in 0..3 {
        let fx_freq = f64::from(fx_counts[index]) / n;
        let ref_freq = f64::from(ref_counts[index]) / n;
        assert!(
            (fx_freq - ref_freq).abs() < 0.02,
            "class {index}: fx {fx_freq} vs ref {ref_freq}"
        );
    }
}
