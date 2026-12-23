// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Unit vectors and property tests for `integer-ucb-log2/v1` scoring
//! arithmetic. Seeded selection behavior lives in
//! `lns_operator_selection_ucb_selection.rs`.

#![cfg(not(target_arch = "wasm32"))]
#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]
#![expect(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "wide-integer reference oracles floor-divide deliberately, mirroring the locked spec"
)]

use constraint_solver_core::{
    DEFAULT_UCB_COEFFICIENT_PPM, UCB_SCALE_Q, UcbArithmeticError, UcbScore,
};
use proptest::prelude::*;

const Q_SQUARED_U128: u128 = 1_000_000_000_000;

/// Independent wide-integer oracle for the exploration root term.
fn reference_root_q(total_pulls: u64, arm_pulls: u64) -> u64 {
    let horizon = u128::from(total_pulls) + 1;
    let log2 = u128::from(horizon.ilog2()).max(1);
    let ratio = log2 * Q_SQUARED_U128 / u128::from(arm_pulls);
    u64::try_from(ratio.isqrt()).expect("root ratio fits u64")
}

#[test]
fn scale_and_default_coefficient_match_locked_spec() {
    assert_eq!(UCB_SCALE_Q, 1_000_000);
    assert_eq!(DEFAULT_UCB_COEFFICIENT_PPM, 3_000_000);
}

#[test]
fn mean_truncates_toward_zero_for_negative_rewards() {
    // -5 * Q / 3 = -1_666_666.67: trunc toward zero, NOT floor (-1_666_667).
    assert_eq!(UcbScore::mean_q(-5, 3), Ok(-1_666_666));
    assert_eq!(UcbScore::mean_q(5, 3), Ok(1_666_666));
    assert_eq!(UcbScore::mean_q(-6, 3), Ok(-2_000_000));
}

#[test]
fn exploration_uses_floored_log2_with_minimum_one() {
    // total_pulls = 0: horizon 1, ilog2 = 0, clamped to 1.
    // ratio = 1 * Q^2 / 1 = 10^12, isqrt = 10^6.
    assert_eq!(UcbScore::exploration_root_q(0, 1), Ok(1_000_000));
    // total_pulls = 7: horizon 8, ilog2 = 3; ratio = 3 * 10^12 / 2 = 1.5 * 10^12.
    assert_eq!(UcbScore::exploration_root_q(7, 2), Ok(1_224_744));
}

#[test]
fn exploration_bonus_floors_after_coefficient_scaling() {
    assert_eq!(
        UcbScore::exploration_q(DEFAULT_UCB_COEFFICIENT_PPM, 1_000_000),
        Ok(3_000_000)
    );
    // 50_000 * 1_224_744 / 10^6 = 61_237.2 -> floor 61_237.
    assert_eq!(UcbScore::exploration_q(50_000, 1_224_744), Ok(61_237));
    assert_eq!(UcbScore::exploration_q(0, 1_000_000), Ok(0));
}

#[test]
fn full_score_composes_mean_and_exploration() {
    let score = UcbScore::compute(-5, 3, 7, DEFAULT_UCB_COEFFICIENT_PPM)
        .expect("in-range inputs must score");
    assert_eq!(score.mean_q, -1_666_666);
    // horizon 8 -> ilog2 = 3; ratio = 3 * 10^12 / 3 = 10^12; isqrt = 10^6.
    assert_eq!(score.root_q, 1_000_000);
    assert_eq!(score.exploration_q, 3_000_000);
    assert_eq!(score.ucb_q, 1_333_334);
}

#[test]
fn zero_pull_arms_are_typed_errors_not_scores() {
    assert_eq!(
        UcbScore::mean_q(1, 0),
        Err(UcbArithmeticError::ZeroArmPulls)
    );
    assert_eq!(
        UcbScore::exploration_root_q(10, 0),
        Err(UcbArithmeticError::ZeroArmPulls)
    );
    assert_eq!(
        UcbScore::compute(1, 0, 10, DEFAULT_UCB_COEFFICIENT_PPM),
        Err(UcbArithmeticError::ZeroArmPulls)
    );
}

#[test]
fn overflow_paths_are_typed_and_never_saturate() {
    assert_eq!(
        UcbScore::mean_q(i64::MAX, 1),
        Err(UcbArithmeticError::MeanOverflow)
    );
    assert_eq!(
        UcbScore::exploration_root_q(u64::MAX, 1),
        Err(UcbArithmeticError::TotalPullsOverflow)
    );
    assert_eq!(
        UcbScore::exploration_q(u64::MAX, u64::MAX),
        Err(UcbArithmeticError::ExplorationOverflow)
    );
}

proptest! {
    /// Scoring never panics: every input is Ok or a typed error.
    #[test]
    fn compute_is_total(
        reward_sum in any::<i64>(),
        arm_pulls in any::<u64>(),
        total_pulls in any::<u64>(),
        coefficient_ppm in any::<u64>(),
    ) {
        let _result = UcbScore::compute(reward_sum, arm_pulls, total_pulls, coefficient_ppm);
    }

    /// The 64-bit root term matches an independent 128-bit oracle.
    #[test]
    fn root_matches_wide_reference(
        total_pulls in 0_u64..u64::MAX,
        arm_pulls in 1_u64..=u64::MAX,
    ) {
        let live = UcbScore::exploration_root_q(total_pulls, arm_pulls)
            .expect("non-zero pulls in u64 range must not overflow");
        prop_assert_eq!(live, reference_root_q(total_pulls, arm_pulls));
    }

    /// floor_sqrt bracketing: root^2 <= ratio < (root + 1)^2.
    #[test]
    fn root_is_floor_sqrt(total_pulls in 0_u64..u64::MAX, arm_pulls in 1_u64..=u64::MAX) {
        let root = u128::from(
            UcbScore::exploration_root_q(total_pulls, arm_pulls)
                .expect("non-zero pulls in u64 range must not overflow"),
        );
        let horizon = u128::from(total_pulls) + 1;
        let ratio = u128::from(horizon.ilog2()).max(1) * Q_SQUARED_U128 / u128::from(arm_pulls);
        prop_assert!(root * root <= ratio);
        prop_assert!((root + 1) * (root + 1) > ratio);
    }

    /// Mean matches a 128-bit trunc-toward-zero oracle in the safe range.
    #[test]
    fn mean_matches_wide_reference(
        reward_sum in -9_000_000_000_000_i64..=9_000_000_000_000_i64,
        arm_pulls in 1_u64..=u64::MAX / 2,
    ) {
        let live = UcbScore::mean_q(reward_sum, arm_pulls)
            .expect("in-range mean must not overflow");
        let wide = i128::from(reward_sum) * i128::from(UCB_SCALE_Q) / i128::from(arm_pulls);
        prop_assert_eq!(i128::from(live), wide);
    }

    /// Exploration decreases (weakly) as an arm accumulates pulls.
    #[test]
    fn exploration_monotone_in_arm_pulls(
        total_pulls in 0_u64..=1_000_000_000,
        arm_pulls in 1_u64..1_000_000_000,
    ) {
        let fewer = UcbScore::exploration_root_q(total_pulls, arm_pulls)
            .expect("in-range pulls must not overflow");
        let more = UcbScore::exploration_root_q(total_pulls, arm_pulls + 1)
            .expect("in-range pulls must not overflow");
        prop_assert!(more <= fewer);
    }

    /// Exploration increases (weakly) as the eligible total grows.
    #[test]
    fn exploration_monotone_in_total_pulls(
        total_pulls in 0_u64..1_000_000_000,
        arm_pulls in 1_u64..=1_000_000_000,
    ) {
        let now = UcbScore::exploration_root_q(total_pulls, arm_pulls)
            .expect("in-range pulls must not overflow");
        let later = UcbScore::exploration_root_q(total_pulls + 1, arm_pulls)
            .expect("in-range pulls must not overflow");
        prop_assert!(later >= now);
    }
}
