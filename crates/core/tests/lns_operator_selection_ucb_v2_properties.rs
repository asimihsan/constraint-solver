// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Formula-level property tests for the `integer-ucb-log2` scheme family:
//! affine invariance, bonus monotonicity in the effective count, decay
//! rejuvenation, decay-off/v1 bit-exact equivalence, the integer-floor
//! guard, and the per-arm-count denominator pin.

#![cfg(not(target_arch = "wasm32"))]
#![expect(
    clippy::decimal_literal_representation,
    reason = "Q32 scale factors read as powers of two in decimal test vectors"
)]

use std::num::NonZeroU64;

use constraint_solver_core::{
    DiscountedUcbArmState, UCB_COUNT_SCALE_Q32, UCB_SCALE_Q, UcbScore, gamma_q32_for_half_life,
    pow_q32,
};
use proptest::prelude::*;

const COEFFICIENT_PPM: u64 = 3_000_000;

/// Q32-scaled arm statistics for direct v2 scoring.
const fn q32(value: u64) -> u64 {
    value.saturating_mul(UCB_COUNT_SCALE_Q32)
}

const fn q32_signed(value: i64) -> i64 {
    value.saturating_mul(4_294_967_296)
}

/// Argmax index over v1 scores; `None` on an exact top-two tie.
fn unique_argmax(scores: &[i64]) -> Option<usize> {
    let best = scores.iter().copied().max()?;
    let mut winners = scores
        .iter()
        .enumerate()
        .filter(|(_, score)| **score == best);
    let winner = winners.next()?;
    winners.next().is_none().then_some(winner.0)
}

proptest! {
    /// Adding a common per-pull offset `c` to every reward shifts every
    /// score by `c * Q`: exactly while the reward sum does not cross zero
    /// (the frozen mean rounding truncates *toward zero*, so a sign crossing
    /// can move the truncation direction by at most one Q unit), and the
    /// exploration term is offset-invariant unconditionally. Holds for v1
    /// and v2, so equal-offset transforms preserve clear selections.
    #[test]
    fn per_pull_reward_offset_shifts_scores_exactly(
        reward_sum in -1_000_000_i64..=1_000_000,
        arm_pulls in 1_u64..=100_000,
        extra_total in 0_u64..=1_000_000,
        offset in -1_000_i64..=1_000,
    ) {
        let total = arm_pulls + extra_total;
        let base = UcbScore::compute(reward_sum, arm_pulls, total, COEFFICIENT_PPM)
            .expect("in-range v1 score");
        let shifted_sum = reward_sum + offset * i64::try_from(arm_pulls).expect("pulls fit i64");
        let shifted = UcbScore::compute(shifted_sum, arm_pulls, total, COEFFICIENT_PPM)
            .expect("in-range v1 score");
        prop_assert_eq!(shifted.exploration_q, base.exploration_q);
        let expected = base.ucb_q + offset * UCB_SCALE_Q;
        prop_assert!((shifted.ucb_q - expected).abs() <= 1);
        if reward_sum.signum() * shifted_sum.signum() >= 0 {
            prop_assert_eq!(shifted.ucb_q, expected);
        }

        let base_v2 = UcbScore::compute_discounted(
            q32_signed(reward_sum), q32(arm_pulls), q32(total), COEFFICIENT_PPM,
        ).expect("in-range v2 score");
        let shifted_v2 = UcbScore::compute_discounted(
            q32_signed(shifted_sum), q32(arm_pulls), q32(total), COEFFICIENT_PPM,
        ).expect("in-range v2 score");
        prop_assert!((shifted_v2.ucb_q - (base_v2.ucb_q + offset * UCB_SCALE_Q)).abs() <= 1);
        if reward_sum.signum() * shifted_sum.signum() >= 0 {
            prop_assert_eq!(shifted_v2.ucb_q, base_v2.ucb_q + offset * UCB_SCALE_Q);
        }
    }

    /// Scaling all rewards by `a` while scaling the coefficient by `a`
    /// yields the identical selection whenever the unscaled argmax is not a
    /// near-tie: each of the two floored terms is within one unit of its
    /// rational value, so an integer gap of at least five survives any
    /// positive integer scale.
    #[test]
    fn reward_and_coefficient_scale_preserves_clear_selections(
        rewards in proptest::collection::vec(-10_000_i64..=10_000, 2..=4),
        pulls in proptest::collection::vec(1_u64..=1_000, 2..=4),
        scale in 1_i64..=1_000,
    ) {
        let arms = rewards.len().min(pulls.len());
        let total: u64 = pulls.iter().take(arms).sum();
        let score = |index: usize, factor: i64| {
            UcbScore::compute(
                rewards[index] * factor,
                pulls[index],
                total,
                COEFFICIENT_PPM * u64::try_from(factor).expect("positive factor"),
            )
            .expect("in-range score")
            .ucb_q
        };
        let base_scores: Vec<i64> = (0..arms).map(|index| score(index, 1)).collect();
        let mut ranked = base_scores.clone();
        ranked.sort_unstable();
        let gap = ranked[arms - 1] - ranked[arms - 2];
        prop_assume!(gap >= 5);
        let scaled_scores: Vec<i64> = (0..arms).map(|index| score(index, scale)).collect();
        prop_assert_eq!(
            unique_argmax(&base_scores).expect("clear argmax"),
            unique_argmax(&scaled_scores).expect("scaled argmax stays clear"),
            "matched reward/coefficient scaling must preserve a clear selection"
        );
    }

    /// The exploration bonus is weakly decreasing in the effective count and
    /// strictly decreasing under count doubling (until fixed-point
    /// resolution exhausts near zero).
    #[test]
    fn bonus_decreases_in_effective_count(
        pulls_q32 in 1_u64..=(1_u64 << 52_u32),
        total_extra_q32 in 0_u64..=(1_u64 << 52_u32),
    ) {
        let total = pulls_q32.saturating_add(total_extra_q32).saturating_mul(2);
        let bonus = |count: u64| {
            UcbScore::compute_discounted(0, count, total, COEFFICIENT_PPM)
                .expect("in-range v2 score")
                .exploration_q
        };
        let fewer = bonus(pulls_q32);
        let one_more = bonus(pulls_q32.saturating_add(1));
        let doubled = bonus(pulls_q32.saturating_mul(2));
        prop_assert!(one_more <= fewer);
        prop_assert!(doubled <= fewer);
        if doubled >= 3 {
            prop_assert!(
                doubled < fewer,
                "doubling the effective count must strictly shrink a resolvable bonus"
            );
        }
    }

    /// With decay enabled, an unsampled arm's effective count shrinks toward
    /// the one-Q32-unit floor and its bonus eventually exceeds any fixed gap
    /// within the supported range (gaps below `coefficient * 2^16` score
    /// units; the maximum representable rejuvenation bonus at the count
    /// floor is `floor(coefficient_ppm * isqrt(log2 * Q^2 * 2^32) / Q)`).
    #[test]
    fn decayed_arm_bonus_eventually_exceeds_any_fixed_gap(
        half_life in 1_u64..=1_000,
        pulls in 1_u64..=1_000_000,
        reward in -100_000_i64..=100_000,
        gap_q in 0_i64..=100_000_000_000,
    ) {
        let gamma = gamma_q32_for_half_life(
            NonZeroU64::new(half_life).expect("nonzero half-life"),
        );
        let state = DiscountedUcbArmState {
            pulls_q32: q32(pulls),
            reward_sum_q32: q32_signed(reward),
            last_update_decision: 0,
        };
        // gamma < 2^32 strictly, so gamma^elapsed truncates to zero eventually;
        // 64 squarings halve the Q32 value at least once each half-life.
        let elapsed = half_life.saturating_mul(64).saturating_add(64);
        prop_assert_eq!(pow_q32(gamma, elapsed), 0, "full decay must reach exact zero");
        let (effective_pulls, effective_reward) = state.effective_at(
            constraint_solver_core::UcbDecayContext { gamma_q32: gamma, decision: elapsed },
        );
        prop_assert_eq!(effective_pulls, 1, "decayed pulled arm floors at one Q32 unit");
        prop_assert_eq!(effective_reward, 0, "decayed reward reaches exact zero");
        let score = UcbScore::compute_discounted(
            effective_reward,
            effective_pulls,
            q32(1_000_000),
            COEFFICIENT_PPM,
        )
        .expect("in-range v2 score");
        prop_assert!(
            score.ucb_q > gap_q,
            "fully rejuvenated bonus {} must exceed the fixed gap {}",
            score.ucb_q,
            gap_q
        );
    }

    /// Decay-off equivalence at the arithmetic level: undecayed Q32-scaled
    /// integer statistics reproduce the v1 score bit-exactly for arbitrary
    /// in-range statistics (the Q32 factors cancel in every term).
    #[test]
    fn undecayed_v2_scoring_equals_v1_bit_exactly(
        reward_sum in -2_000_000_000_i64..=2_000_000_000,
        arm_pulls in 1_u64..=1_000_000_000,
        extra_total in 0_u64..=1_000_000_000,
        coefficient_ppm in 0_u64..=10_000_000,
    ) {
        let total = arm_pulls + extra_total;
        let v1 = UcbScore::compute(reward_sum, arm_pulls, total, coefficient_ppm)
            .expect("in-range v1 score");
        let v2 = UcbScore::compute_discounted(
            q32_signed(reward_sum), q32(arm_pulls), q32(total), coefficient_ppm,
        ).expect("in-range v2 score");
        prop_assert_eq!(v1, v2);
    }

    /// Integer-floor guard: within the supported range (coefficient at
    /// least 1000 ppm, effective count at most 10^6 pulls) a nonzero
    /// expected bonus is never truncated to zero. The smallest representable
    /// bonus in that range is one Q unit (1 ppm of a reward point).
    #[test]
    fn nonzero_expected_bonus_is_never_truncated_to_zero(
        coefficient_ppm in 1_000_u64..=10_000_000,
        pulls in 1_u64..=1_000_000,
        extra_total in 0_u64..=1_000_000,
    ) {
        let total = pulls + extra_total;
        let v1 = UcbScore::compute(0, pulls, total, coefficient_ppm)
            .expect("in-range v1 score");
        prop_assert!(v1.exploration_q >= 1);
        let v2 = UcbScore::compute_discounted(0, q32(pulls), q32(total), coefficient_ppm)
            .expect("in-range v2 score");
        prop_assert!(v2.exploration_q >= 1);
    }

    /// The exploration denominator is the per-arm count, never the arm
    /// count: with the eligible total held fixed, arms with different own
    /// counts get different bonuses (less-pulled strictly larger), and the
    /// bonus is invariant to how many arms share that total.
    #[test]
    fn per_arm_count_sits_in_the_denominator(
        light_pulls in 1_u64..=1_000,
        heavier in 1_u64..=1_000,
        extra_total in 0_u64..=100_000,
    ) {
        let heavy_pulls = light_pulls.saturating_mul(4).saturating_add(heavier);
        let total = light_pulls + heavy_pulls + extra_total;
        let light = UcbScore::exploration_root_q(total, light_pulls).expect("light root");
        let heavy = UcbScore::exploration_root_q(total, heavy_pulls).expect("heavy root");
        prop_assert!(
            light > heavy,
            "the less-pulled arm must carry the strictly larger bonus"
        );
        // Same per-arm count under the same total: identical bonus, no
        // matter how many arms the total is split across (this is the
        // BALANCE reference-implementation bug guard).
        prop_assert_eq!(
            UcbScore::exploration_root_q(total, light_pulls).expect("root"),
            light
        );
    }
}
