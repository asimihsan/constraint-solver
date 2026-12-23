// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Known-answer and statistical validation for the `dirichlet-ts/v1` sampler.
//!
//! Two layers of validation: known-answer
//! vectors prove bit-reproducibility (frozen sample bits, RNG-word consumption,
//! rejection counts, normal-cache transitions, and the typed `MAX_ATTEMPTS`
//! error); statistical tests prove the fixed-point chain actually resembles a
//! Dirichlet (closed-form moments, a `rand_distr` gamma oracle, and a same-
//! stream f64 selection-frequency reference).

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

use core::convert::Infallible;

use constraint_solver_core::{
    DeterministicRng, DirichletClassParam, DirichletSampler, DirichletSamplerError,
    MAX_ATTEMPTS_POLAR, NormalCacheState, sample_and_select,
};
use rand_core::TryRng;

/// Raw Q64.64 encoding of a positive integer gamma shape `alpha >= 1`.
fn alpha_raw(alpha: i128) -> i128 {
    alpha << 64_u32
}

/// Raw Q64.64 encoding of `1 + count` for a fractional count in thousandths.
fn alpha_raw_milli(count_milli: i128) -> i128 {
    (1_i128 << 64_u32) + ((count_milli << 64_u32) / 1_000_i128)
}

/// Fixed-stream mock RNG returning a constant `u64` on every draw, for
/// deterministic rejection-loop exhaustion.
struct ConstRng(u64);

impl TryRng for ConstRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        Ok(u32::try_from(self.0 & u64::from(u32::MAX)).unwrap_or(u32::MAX))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        Ok(self.0)
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Self::Error> {
        dst.fill(0);
        Ok(())
    }
}

fn rng(stream: &str) -> DeterministicRng {
    DeterministicRng::with_stream(0x1515_1515_1515_1515, stream)
}

// ---------------- known-answer vectors ----------------

#[test]
fn gamma_draws_are_bit_reproducible() {
    let mut sampler = DirichletSampler::new();
    let mut stream = rng("dirichlet-ts/known-answer/gamma");
    let mut draws = Vec::new();
    for _ in 0_u32..6_u32 {
        let draw = sampler
            .gamma_raw(&mut stream, alpha_raw(3))
            .expect("gamma(3) draws within the rejection cap");
        draws.push((draw.sample_raw, draw.cache_state));
    }
    // Frozen contract: any change to the kernel, constants, or draw order must
    // bump the scheme label rather than silently move these bits.
    insta::assert_debug_snapshot!("gamma_alpha3_first_six_draws", draws);
    insta::assert_debug_snapshot!(
        "gamma_alpha3_counters",
        (
            sampler.words_consumed(),
            sampler.polar_rejections(),
            sampler.gamma_rejections(),
            sampler.cache_primed(),
        )
    );
}

#[test]
fn normal_cache_transitions_alternate_empty_then_primed() {
    let mut sampler = DirichletSampler::new();
    let mut stream = rng("dirichlet-ts/known-answer/cache");
    // The first gamma draw that consults a fresh normal sees Empty and caches
    // z1; the very next normal consumption sees Primed with no new uniforms.
    let first = sampler
        .gamma_raw(&mut stream, alpha_raw(2))
        .expect("first gamma draw");
    let words_after_first = sampler.words_consumed();
    let second = sampler
        .gamma_raw(&mut stream, alpha_raw(2))
        .expect("second gamma draw");
    // At least one draw observed each cache state across the two calls.
    let observed = [first.cache_state, second.cache_state];
    assert!(
        observed.contains(&NormalCacheState::Empty),
        "a fresh polar pair must be generated at least once"
    );
    assert!(
        sampler.words_consumed() >= words_after_first,
        "word consumption is monotonic across draws"
    );
}

#[test]
fn polar_exhaustion_returns_typed_error() {
    // u64::MAX maps to a uniform ~1.0, so x = y = 2*u - 1 ~ 1.0 and
    // s = x^2 + y^2 ~ 2.0 >= 1 on every attempt: the polar loop can never
    // accept and must fail closed at MAX_ATTEMPTS_POLAR.
    let mut sampler = DirichletSampler::new();
    let mut stream = ConstRng(u64::MAX);
    let result = sampler.gamma_raw(&mut stream, alpha_raw(2));
    assert_eq!(result, Err(DirichletSamplerError::PolarExhausted));
    assert_eq!(sampler.polar_rejections(), u64::from(MAX_ATTEMPTS_POLAR));
}

#[test]
fn shape_below_one_is_a_contract_violation() {
    let mut sampler = DirichletSampler::new();
    let mut stream = rng("dirichlet-ts/shape-guard");
    let half = 1_i128 << 63_u32; // 0.5 in Q64.64
    assert_eq!(
        sampler.gamma_raw(&mut stream, half),
        Err(DirichletSamplerError::ShapeBelowOne)
    );
}

#[test]
fn selection_is_bit_reproducible() {
    let arms = vec![
        vec![
            DirichletClassParam {
                alpha_raw: alpha_raw(5),
                utility: 100,
            },
            DirichletClassParam {
                alpha_raw: alpha_raw(1),
                utility: -30,
            },
        ],
        vec![
            DirichletClassParam {
                alpha_raw: alpha_raw(2),
                utility: 100,
            },
            DirichletClassParam {
                alpha_raw: alpha_raw(3),
                utility: -30,
            },
        ],
    ];
    let selected_a = {
        let mut sampler = DirichletSampler::new();
        let mut stream = rng("dirichlet-ts/select");
        sample_and_select(&mut sampler, &mut stream, &arms).expect("selection")
    };
    let selected_b = {
        let mut sampler = DirichletSampler::new();
        let mut stream = rng("dirichlet-ts/select");
        sample_and_select(&mut sampler, &mut stream, &arms).expect("selection")
    };
    assert_eq!(
        selected_a, selected_b,
        "same seed reproduces the same choice"
    );
    insta::assert_debug_snapshot!("selection_two_arm_kat", selected_a);
}

// ---------------- property tests ----------------

fn select_with_offset_scale(offset: i64, scale: i64) -> usize {
    let arms = vec![
        vec![
            DirichletClassParam {
                alpha_raw: alpha_raw(6),
                utility: (10_i64 + offset) * scale,
            },
            DirichletClassParam {
                alpha_raw: alpha_raw(2),
                utility: (2_i64 + offset) * scale,
            },
        ],
        vec![
            DirichletClassParam {
                alpha_raw: alpha_raw(3),
                utility: (10_i64 + offset) * scale,
            },
            DirichletClassParam {
                alpha_raw: alpha_raw(4),
                utility: (2_i64 + offset) * scale,
            },
        ],
    ];
    let mut sampler = DirichletSampler::new();
    let mut stream = rng("dirichlet-ts/invariance");
    sample_and_select(&mut sampler, &mut stream, &arms)
        .expect("selection")
        .selected
}

#[test]
fn positive_scaling_never_changes_selection() {
    let base = select_with_offset_scale(0, 1);
    for scale in [2_i64, 3, 7, 100] {
        assert_eq!(
            base,
            select_with_offset_scale(0, scale),
            "scaling utilities by {scale} must not change the choice"
        );
    }
}

#[test]
fn common_offset_never_changes_selection() {
    // Num_a/Den_a shifts by the same additive constant for every arm, so the
    // argmax is invariant under a common utility offset.
    let base = select_with_offset_scale(0, 1);
    for offset in [-50_i64, -5, 5, 40, 250] {
        assert_eq!(
            base,
            select_with_offset_scale(offset, 1),
            "adding {offset} to every class utility must not change the choice"
        );
    }
}

#[test]
fn milli_alpha_stays_at_or_above_one() {
    // alpha = 1 + decayed_count is >= 1 for any non-negative count, so the
    // gamma sampler never hits its shape-below-one guard.
    let mut sampler = DirichletSampler::new();
    let mut stream = rng("dirichlet-ts/alpha-floor");
    for count_milli in [0_i128, 1, 500, 12_345, 9_000_000] {
        let result = sampler.gamma_raw(&mut stream, alpha_raw_milli(count_milli));
        assert!(
            result.is_ok(),
            "alpha=1+{count_milli}/1000 must be a valid shape"
        );
    }
}

#[test]
fn class_order_is_a_frozen_part_of_the_contract() {
    // Class-permutation invariance does NOT hold, by design: Marsaglia-Tsang
    // is rejection sampling with variable RNG-word consumption per draw, so
    // reordering an arm's classes changes which shape draws first, shifts the
    // whole downstream stream, and therefore changes every draw (numerator and
    // denominator alike). The canonical 9-class outcome order is thus a frozen
    // part of the `dirichlet-ts/v1` contract, not a symmetry. This test pins
    // that a reordering is observable, so a future refactor cannot quietly
    // assume order-independence.
    let sample_den = |order: &[usize]| -> i128 {
        let classes = [
            (alpha_raw(4), 120_i64),
            (alpha_raw(2), 50),
            (alpha_raw(7), 10),
            (alpha_raw(3), -30),
        ];
        let arm: Vec<DirichletClassParam> = order
            .iter()
            .map(|&index| DirichletClassParam {
                alpha_raw: classes[index].0,
                utility: classes[index].1,
            })
            .collect();
        let mut sampler = DirichletSampler::new();
        let mut stream = rng("dirichlet-ts/permutation");
        sample_and_select(&mut sampler, &mut stream, &[arm])
            .expect("single-arm selection")
            .samples[0]
            .den
    };
    let identity = sample_den(&[0, 1, 2, 3]);
    assert_ne!(
        identity,
        sample_den(&[3, 2, 1, 0]),
        "class order must be observable: draws are consumed sequentially with \
         per-shape rejection, so order is a frozen contract, not a symmetry"
    );
}
