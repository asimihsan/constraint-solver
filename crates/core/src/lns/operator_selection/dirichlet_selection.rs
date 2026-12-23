// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! `dirichlet-ts/v1` selection rule: one Dirichlet posterior sample per arm,
//! ranked by sampled expected utility without any division.
//!
//! Per decision, per eligible arm `a`, one independent `G_aj ~ Gamma(alpha_aj,
//! 1)` is drawn per outcome class `j`. The sampled expected utility is the
//! rational pair `(Num_a, Den_a) = (sum_j r_j * G_aj, sum_j G_aj)` with the
//! tiered class utilities `r_j`. Arms compare by the widened 256-bit cross
//! product `Num_a * Den_b <?> Num_b * Den_a` — the Dirichlet components are
//! never materialized (normalization cancels), and there is no log-sum-exp
//! path. Exact rational ties break by the existing seeded reservoir draw.
//!
//! Draw order is canonical: arms in slot order, one class at a time, so RNG
//! consumption is a deterministic function of the eligible-arm set and the
//! alpha state.

use serde::{Deserialize, Serialize};

use crate::ReproducibleRng;

use super::dirichlet_fx::rational_cmp;
use super::dirichlet_sampler::{DirichletSampler, DirichletSamplerError};

/// One outcome class of one arm: its Dirichlet concentration and tiered utility.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirichletClassParam {
    /// Raw Q64.64 bits of `alpha_aj = 1 + decayed_count_aj` (`>= 1.0`).
    pub alpha_raw: i128,
    /// Tiered class utility `r_j` (quality + reliability points).
    pub utility: i64,
}

/// Per-arm sampled rational pair, recorded as replayable decision evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct DirichletArmSample {
    /// Sampled numerator `Num_a = sum_j r_j * G_aj` (raw Q64.64 * utility).
    pub num: i128,
    /// Sampled denominator `Den_a = sum_j G_aj` (raw Q64.64), always positive.
    pub den: i128,
}

/// Per-decision `dirichlet-ts/v1` sampler evidence: enough to replay the draw
/// and audit selection frequencies offline.
///
/// Records the decision's decay-clock index, the exact `u64` words consumed
/// from the seeded stream, the polar-normal and Marsaglia–Tsang rejection
/// counts, and whether the versioned polar-normal cache held a value at the
/// end of the decision (its state feeds the next decision's word consumption).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct DirichletDecisionEvidence {
    /// Selection-decision index (the lazy-decay clock) this draw ran at.
    pub decision: u64,
    /// `u64` words consumed from the seeded stream during sampling.
    pub words_consumed: u64,
    /// Rejected polar-normal attempts across the decision.
    pub polar_rejections: u64,
    /// Rejected Marsaglia–Tsang gamma attempts across the decision.
    pub gamma_rejections: u64,
    /// Whether the polar-normal cache held a value after the decision.
    pub cache_primed: bool,
}

/// Outcome of one `dirichlet-ts/v1` decision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirichletSelection {
    /// Winning index into the eligible-arm slice passed to [`sample_and_select`].
    pub selected: usize,
    /// Per-arm sampled rational pairs in eligible-arm order.
    pub samples: Vec<DirichletArmSample>,
}

/// Draws one Dirichlet posterior sample per arm and returns the argmax by
/// sampled expected utility, with seeded reservoir tie-breaking.
///
/// `arms` must be nonempty and in canonical eligible-arm order; each arm lists
/// its classes in the same canonical order. The sampler's per-decision counters
/// should be reset by the caller beforehand so the returned evidence reflects
/// exactly this decision.
pub fn sample_and_select(
    sampler: &mut DirichletSampler,
    rng: &mut impl ReproducibleRng,
    arms: &[Vec<DirichletClassParam>],
) -> Result<DirichletSelection, DirichletSamplerError> {
    let mut samples = Vec::with_capacity(arms.len());
    for classes in arms {
        samples.push(sample_arm(sampler, rng, classes)?);
    }
    let selected = argmax(&samples, rng);
    Ok(DirichletSelection { selected, samples })
}

/// Samples one arm's rational pair `(Num, Den)` over its classes.
fn sample_arm(
    sampler: &mut DirichletSampler,
    rng: &mut impl ReproducibleRng,
    classes: &[DirichletClassParam],
) -> Result<DirichletArmSample, DirichletSamplerError> {
    let mut num: i128 = 0;
    let mut den: i128 = 0;
    for class in classes {
        let draw = sampler.gamma_raw(rng, class.alpha_raw)?;
        let gamma = draw.sample_raw;
        // Widened accumulation: utility (<= ~2^7) times a gamma raw stays well
        // inside i128; the cross-product comparison widens to 256 bits.
        let weighted = i128::from(class.utility)
            .checked_mul(gamma)
            .ok_or(DirichletSamplerError::ArithmeticOverflow)?;
        num = num
            .checked_add(weighted)
            .ok_or(DirichletSamplerError::ArithmeticOverflow)?;
        den = den
            .checked_add(gamma)
            .ok_or(DirichletSamplerError::ArithmeticOverflow)?;
    }
    // `den` sums J gamma draws, each with raw > 0 by the sampler's accept
    // guard, so `den > 0` and the rational comparison denominator is valid.
    Ok(DirichletArmSample { num, den })
}

/// Argmax over `Num_a / Den_a` by exact widened cross product, with a seeded
/// reservoir draw breaking exact rational ties uniformly.
fn argmax(samples: &[DirichletArmSample], rng: &mut impl ReproducibleRng) -> usize {
    let mut best_index = 0_usize;
    let mut best = samples
        .first()
        .copied()
        .unwrap_or(DirichletArmSample { num: 0, den: 1 });
    let mut tie_count = 1_u64;
    for (index, sample) in samples.iter().enumerate().skip(1) {
        match rational_cmp(sample.num, sample.den, best.num, best.den) {
            core::cmp::Ordering::Greater => {
                best_index = index;
                best = *sample;
                tie_count = 1;
            }
            core::cmp::Ordering::Equal => {
                tie_count = tie_count.saturating_add(1);
                if rng.choose_u64_below(tie_count) == Some(0) {
                    best_index = index;
                    best = *sample;
                }
            }
            core::cmp::Ordering::Less => {}
        }
    }
    best_index
}
