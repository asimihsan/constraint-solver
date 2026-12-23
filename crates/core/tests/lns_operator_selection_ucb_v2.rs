// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Known-answer vectors freezing the `integer-ucb-log2/v2` discounted-UCB
//! contract: the Q32 decay-factor derivation, the lazy-decay power path, a
//! full seeded selection sequence (config, per-decision discounted
//! statistics, selected arms, epsilon-floor draws, RNG consumption), the
//! versioned arm-state serialization, and the byte-compatibility of the
//! decay-off configuration surface.
//!
//! Vectors were generated once from the implementation and frozen. Any change
//! to these bytes or scores requires a new scheme label.

#![cfg(not(target_arch = "wasm32"))]
#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]
#![expect(
    clippy::decimal_literal_representation,
    reason = "known-answer vectors are frozen decimal literals by design"
)]

#[path = "support/lns_ucb_portfolio.rs"]
mod ucb_portfolio;
use ucb_portfolio::{credit, ucb_selector_with_config, v2_config};

use std::num::NonZeroU64;

use constraint_solver_core::{
    DiscountedUcbArmState, NeighborhoodSelector as _, UCB_COUNT_SCALE_Q32, UCB_DECAY_HALF_Q32,
    UCB_SCHEME_LABEL_V1, UCB_SCHEME_LABEL_V2, UcbArmState, UcbArmStateVersionError, UcbConfig,
    UcbScore, VersionedUcbArmState, gamma_q32_for_half_life, pow_q32,
};

const fn half_life(decisions: u64) -> NonZeroU64 {
    match NonZeroU64::new(decisions) {
        Some(value) => value,
        None => NonZeroU64::MIN,
    }
}

#[test]
fn gamma_derivation_matches_frozen_vectors() {
    // Largest g < 2^32 with pow_q32(g, h) <= 2^31, per the frozen spec.
    for (half_life_decisions, expected_gamma_q32) in [
        (1_u64, 2_147_483_648_u64),
        (2, 3_037_000_500),
        (4, 3_611_622_603),
        (50, 4_235_837_212),
        (100, 4_265_299_790),
        (329, 4_285_928_054),
        (1_000, 4_291_991_283),
        (100_000, 4_294_937_526),
        (1_000_000_000, 4_294_967_293),
    ] {
        let gamma = gamma_q32_for_half_life(half_life(half_life_decisions));
        assert_eq!(
            gamma, expected_gamma_q32,
            "gamma for half-life {half_life_decisions} drifted from the frozen vector"
        );
        // Self-consistency: after exactly h decayed decisions a statistic is
        // at most half; one more Q32 unit of gamma would exceed half.
        assert!(pow_q32(gamma, half_life_decisions) <= UCB_DECAY_HALF_Q32);
        assert!(pow_q32(gamma.saturating_add(1), half_life_decisions) > UCB_DECAY_HALF_Q32);
    }
}

#[test]
fn gamma_power_path_matches_frozen_vectors() {
    let gamma = gamma_q32_for_half_life(half_life(4));
    for (elapsed, expected_q32) in [
        (0_u64, 4_294_967_296_u64),
        (1, 3_611_622_603),
        (2, 3_037_000_500),
        (3, 2_553_802_833),
        (4, 2_147_483_648),
        (8, 1_073_741_824),
        (100, 128),
    ] {
        assert_eq!(
            pow_q32(gamma, elapsed),
            expected_q32,
            "gamma^{elapsed} drifted from the frozen vector"
        );
    }
}

#[test]
fn scheme_labels_follow_the_decay_knob_only() {
    assert_eq!(
        UcbConfig::robust_default().scheme_label(),
        UCB_SCHEME_LABEL_V1
    );
    assert_eq!(
        v2_config(0, 50).scheme_label(),
        UCB_SCHEME_LABEL_V1,
        "the epsilon floor alone changes RNG consumption, not the scoring scheme"
    );
    assert_eq!(v2_config(329, 0).scheme_label(), UCB_SCHEME_LABEL_V2);
    assert_eq!(UCB_SCHEME_LABEL_V1, "integer-ucb-log2/v1");
    assert_eq!(UCB_SCHEME_LABEL_V2, "integer-ucb-log2/v2");
}

#[test]
fn default_config_serialization_is_byte_identical_to_v1() {
    // The two v2 knobs are skip-serialized at their disabled defaults, so
    // canonical config JSON (and every digest embedding it) is unchanged.
    let serialized =
        serde_json::to_string(&UcbConfig::robust_default()).expect("config serializes");
    assert_eq!(
        serialized,
        r#"{"coefficient_ppm":3000000,"cold_start_min_pulls":1}"#
    );
    let legacy: UcbConfig = serde_json::from_str(r#"{"coefficient_ppm":275000}"#)
        .expect("legacy payload must still parse");
    assert_eq!(legacy.decay_half_life_decisions, None);
    assert_eq!(legacy.epsilon_floor_per_mille, 0);
}

#[test]
fn v2_config_serialization_round_trips_with_both_knobs() {
    let config = v2_config(329, 20);
    let serialized = serde_json::to_string(&config).expect("config serializes");
    assert_eq!(
        serialized,
        r#"{"coefficient_ppm":3000000,"cold_start_min_pulls":1,"decay_half_life_decisions":329,"epsilon_floor_per_mille":20}"#
    );
    let round_trip: UcbConfig = serde_json::from_str(&serialized).expect("config parses");
    assert_eq!(round_trip, config);
}

#[test]
fn versioned_arm_state_hydration_is_fail_closed_in_both_directions() {
    let lifetime = UcbArmState {
        pulls: 3,
        reward_sum: 42,
    };
    let discounted = DiscountedUcbArmState {
        pulls_q32: 3_u64.saturating_mul(UCB_COUNT_SCALE_Q32),
        reward_sum_q32: 42_i64.saturating_mul(4_294_967_296),
        last_update_decision: 7,
    };
    let v1 = VersionedUcbArmState::V1 { lifetime };
    let v2 = VersionedUcbArmState::V2 {
        lifetime,
        discounted,
    };

    assert_eq!(v1.into_selector_state(false), Ok((lifetime, None)));
    assert_eq!(
        v1.into_selector_state(true),
        Err(UcbArmStateVersionError::V1IntoDecayEnabled),
        "v1 state must never silently enter a decay-enabled selector"
    );
    assert_eq!(
        v2.into_selector_state(true),
        Ok((lifetime, Some(discounted)))
    );
    assert_eq!(
        v2.into_selector_state(false),
        Err(UcbArmStateVersionError::V2IntoDecayDisabled),
        "v2 state must never silently enter a decay-disabled selector"
    );
}

#[test]
fn versioned_arm_state_serialization_carries_schema_tags() {
    let lifetime = UcbArmState {
        pulls: 2,
        reward_sum: -5,
    };
    let v1_json =
        serde_json::to_string(&VersionedUcbArmState::V1 { lifetime }).expect("v1 serializes");
    assert_eq!(
        v1_json,
        r#"{"schema":"ucb-arm-state/v1","lifetime":{"pulls":2,"reward-sum":-5}}"#
    );
    let v2_json = serde_json::to_string(&VersionedUcbArmState::V2 {
        lifetime,
        discounted: DiscountedUcbArmState {
            pulls_q32: 8_589_934_592,
            reward_sum_q32: -21_474_836_480,
            last_update_decision: 3,
        },
    })
    .expect("v2 serializes");
    assert_eq!(
        v2_json,
        r#"{"schema":"ucb-arm-state/v2","lifetime":{"pulls":2,"reward-sum":-5},"discounted":{"pulls-q32":8589934592,"reward-sum-q32":-21474836480,"last-update-decision":3}}"#
    );
    for json in [v1_json, v2_json] {
        let parsed: VersionedUcbArmState = serde_json::from_str(&json).expect("round trip");
        assert_eq!(serde_json::to_string(&parsed).expect("serialize"), json);
    }
}

#[test]
fn discounted_scoring_of_undecayed_integer_counts_matches_v1_bit_exactly() {
    // Q32-scaled integer statistics reduce to the exact v1 arithmetic: the
    // scale factors cancel in the mean, the horizon, and the root ratio.
    for (reward_sum, pulls, total) in [
        (50_i64, 1_u64, 3_u64),
        (-5, 3, 7),
        (0, 2, 9),
        (1_234, 17, 170),
    ] {
        let v1 = UcbScore::compute(reward_sum, pulls, total, 3_000_000).expect("v1 scores");
        let v2 = UcbScore::compute_discounted(
            reward_sum.saturating_mul(4_294_967_296),
            pulls.saturating_mul(UCB_COUNT_SCALE_Q32),
            total.saturating_mul(UCB_COUNT_SCALE_Q32),
            3_000_000,
        )
        .expect("v2 scores");
        assert_eq!(v1, v2, "undecayed v2 must reproduce v1 bit-exactly");
    }
}

/// One frozen decision row of the v2 selection-sequence vector.
#[derive(Debug, PartialEq, Eq)]
struct SequenceRow {
    selected: &'static str,
    floor: Option<(u64, bool)>,
    selected_effective_pulls_q32: u64,
    selected_effective_reward_q32: i64,
}

/// Frozen v2 sequence: three arms (registration order c, a, b), coefficient
/// `3_000_000` ppm, one forced cold-start pull, half-life 4 decisions,
/// epsilon floor 200 per-mille, selection seed 7, iterations 0..8. Rewards
/// are scripted per pull: a +50, b +10, c -8, credited promptly through
/// cumulative ledger summaries. The floor evidence's `drawn_per_mille` is
/// the literal RNG word consumed by the epsilon draw, so this vector also
/// freezes the stream-consumption order (floor word first, then either the
/// uniform floor arm draw or the argmax tie-break draws).
fn run_v2_sequence() -> Vec<SequenceRow> {
    let mut selector = ucb_selector_with_config(v2_config(4, 200));
    let mut pulls = std::collections::BTreeMap::from([("a", 0_u64), ("b", 0), ("c", 0)]);
    let rate = std::collections::BTreeMap::from([("a", 50_i64), ("b", 10), ("c", -8)]);
    let mut rows = Vec::new();
    for iteration in 0_u64..8 {
        let evidence = selector
            .select(&(), iteration, 7)
            .expect("selector should produce a neighborhood")
            .operator_selection
            .expect("operator evidence should be attached");
        assert!(
            evidence.rng.is_some(),
            "seeded v2 selection must report its RNG stream evidence"
        );
        assert_eq!(
            evidence.ucb_scheme.as_deref(),
            Some(UCB_SCHEME_LABEL_V2),
            "decay-enabled decisions must be labeled with the v2 scheme"
        );
        let selected_id = evidence.selected_action().operator_id.as_str().to_owned();
        let arm = selected_id.trim_start_matches("op:").to_owned();
        let selected_row = evidence
            .records
            .iter()
            .find(|record| record.selected)
            .expect("selected record");
        let discounted = selected_row
            .ucb
            .expect("ucb evidence")
            .discounted
            .expect("discounted evidence under the v2 scheme");
        rows.push(SequenceRow {
            selected: match selected_id.as_str() {
                "op:a" => "op:a",
                "op:b" => "op:b",
                _other => "op:c",
            },
            floor: evidence
                .ucb_epsilon_floor
                .map(|floor| (floor.drawn_per_mille, floor.floor_selected)),
            selected_effective_pulls_q32: discounted.effective_pulls_q32,
            selected_effective_reward_q32: discounted.effective_reward_sum_q32,
        });
        let arm_pulls = pulls.get_mut(arm.as_str()).expect("known arm");
        *arm_pulls = arm_pulls.saturating_add(1);
        let quality = rate
            .get(arm.as_str())
            .expect("known arm")
            .saturating_mul(i64::try_from(*arm_pulls).expect("pulls fit i64"));
        credit(&mut selector, &arm, *arm_pulls, quality);
    }
    rows
}

#[test]
fn v2_selection_sequence_matches_frozen_vector() {
    // Reading of the frozen sequence: decisions 1-3 are the seeded cold
    // start (no epsilon word is drawn, `floor: None`); decision 4 draws 96 <
    // 200 and floor-selects op:b uniformly; decisions 5-8 draw above the
    // floor and argmax converges on op:a (mean +50). Effective statistics
    // are exact gamma powers: op:b at decision 4 shows one pull decayed one
    // decision (`2^32 * gamma = 3_611_622_603`), op:a at decision 5 shows
    // one pull decayed three decisions (`2^32 * gamma^3 = 2_553_802_833`).
    let expected = [
        SequenceRow {
            selected: "op:c",
            floor: None,
            selected_effective_pulls_q32: 0,
            selected_effective_reward_q32: 0,
        },
        SequenceRow {
            selected: "op:a",
            floor: None,
            selected_effective_pulls_q32: 0,
            selected_effective_reward_q32: 0,
        },
        SequenceRow {
            selected: "op:b",
            floor: None,
            selected_effective_pulls_q32: 0,
            selected_effective_reward_q32: 0,
        },
        SequenceRow {
            selected: "op:b",
            floor: Some((96, true)),
            selected_effective_pulls_q32: 3_611_622_603,
            selected_effective_reward_q32: 36_116_226_030,
        },
        SequenceRow {
            selected: "op:a",
            floor: Some((909, false)),
            selected_effective_pulls_q32: 2_553_802_833,
            selected_effective_reward_q32: 127_690_141_650,
        },
        SequenceRow {
            selected: "op:a",
            floor: Some((876, false)),
            selected_effective_pulls_q32: 5_759_106_250,
            selected_effective_reward_q32: 287_955_312_531,
        },
        SequenceRow {
            selected: "op:a",
            floor: Some((306, false)),
            selected_effective_pulls_q32: 8_454_434_403,
            selected_effective_reward_q32: 422_721_720_221,
        },
        SequenceRow {
            selected: "op:a",
            floor: Some((756, false)),
            selected_effective_pulls_q32: 10_720_926_185,
            selected_effective_reward_q32: 536_046_309_349,
        },
    ];
    assert_eq!(run_v2_sequence(), expected);

    // Identical state and seed must replay the identical sequence.
    assert_eq!(run_v2_sequence(), expected);
}
