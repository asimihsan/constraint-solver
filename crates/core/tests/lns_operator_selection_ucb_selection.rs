// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Seeded UCB selection behavior: cold start, tie-breaks, reward accounting.
//! Scoring-arithmetic vectors live in `lns_operator_selection_ucb.rs`.

#![cfg(not(target_arch = "wasm32"))]
#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]

#[path = "support/lns_ucb_portfolio.rs"]
mod ucb_portfolio;
use ucb_portfolio::{
    cold_start_visit_order, credit, cumulative_summary, iteration_feedback, min_pulls_config,
    selected_evidence, ucb_selector, ucb_selector_with_config, ucb_slot,
};

use constraint_solver_core::{
    LnsOperatorSelector, NeighborhoodSelector as _, OperatorRewardSummaryObservation,
    OperatorRewardUpdateSource, OperatorSelectionConfigError, OperatorSelectionPolicy, UCB_SCALE_Q,
    UcbConfig,
};
use proptest::prelude::*;

/// Asserts that `order` visits each of the three arms exactly `min_pulls`
/// times: the forced-exploration phase never revisits a satisfied arm while
/// another is still under the threshold (prompt crediting).
fn assert_full_cold_start(order: &[String], min_pulls: u64) {
    for arm in ["op:a", "op:b", "op:c"] {
        let visits = u64::try_from(order.iter().filter(|seen| seen.as_str() == arm).count())
            .expect("visit count fits u64");
        assert_eq!(
            visits, min_pulls,
            "arm {arm} must be pulled exactly {min_pulls} times in {order:?}"
        );
    }
}

#[test]
fn cold_start_visits_every_zero_pull_arm_exactly_once_in_seeded_order() {
    let mut selector = ucb_selector();
    let order = cold_start_visit_order(&mut selector, 7, 1);
    assert_full_cold_start(&order, 1);

    // Identical state and seed must replay the identical seeded order.
    let mut replay = ucb_selector();
    assert_eq!(cold_start_visit_order(&mut replay, 7, 1), order);
}

#[test]
fn cold_start_order_is_seed_derived_not_canonical() {
    // Across a spread of seeds the randomized initialization must produce at
    // least two distinct visit orders; a canonical-order regression would
    // collapse them all to (a, b, c). Each individual order stays exactly
    // reproducible for its seed.
    let mut distinct = std::collections::BTreeSet::new();
    for seed in 0..16_u64 {
        let mut selector = ucb_selector();
        distinct.insert(cold_start_visit_order(&mut selector, seed, 1));
    }
    assert!(
        distinct.len() > 1,
        "seed-derived cold-start order must vary across seeds, got only {distinct:?}"
    );
}

#[test]
fn cold_start_min_pulls_keeps_selection_in_the_under_pulled_set() {
    let mut selector = ucb_selector_with_config(min_pulls_config(2));

    // op:a has met the threshold with the best reward; op:b and op:c are one
    // pull short, so forced exploration must ignore op:a's score.
    credit(&mut selector, "a", 2, 500);
    credit(&mut selector, "b", 1, 1);
    credit(&mut selector, "c", 1, 1);
    for seed in [7_u64, 17, 31] {
        let selected = selected_evidence(&mut selector, seed);
        let id = selected.selected_action().operator_id.as_str().to_owned();
        assert_ne!(
            id, "op:a",
            "arms below cold_start_min_pulls must be forced before any scored arm"
        );
    }
}

#[test]
fn cold_start_min_pulls_deserializes_to_one_when_absent() {
    // Backward compatibility: configs serialized before the field existed
    // must resolve to the documented default of one forced pull.
    let legacy: UcbConfig =
        serde_json::from_str(r#"{"coefficient_ppm": 275000}"#).expect("legacy payload must parse");
    assert_eq!(legacy.coefficient_ppm, 275_000);
    assert_eq!(
        legacy.cold_start_min_pulls.get(),
        1,
        "missing cold_start_min_pulls must default to one pull per arm"
    );
}

#[test]
fn argmax_selects_highest_score_and_reports_deterministic_evidence() {
    let mut selector = ucb_selector();
    credit(&mut selector, "a", 1, 10);
    credit(&mut selector, "b", 1, 50);
    credit(&mut selector, "c", 1, 20);

    let evidence = selected_evidence(&mut selector, 7);
    assert_eq!(evidence.selected_action().operator_id.as_str(), "op:b");
    assert!(
        evidence.rng.is_some(),
        "seeded UCB selection must report its RNG stream evidence"
    );
    let b_row = evidence
        .records
        .iter()
        .find(|record| record.operator_id.as_str() == "op:b")
        .expect("op:b record should be present");
    let b_arm = b_row.ucb.expect("UCB policy should attach arm evidence");
    assert_eq!(b_arm.pulls, 1);
    assert_eq!(b_arm.reward_sum, 50);
    let score = b_arm.score.expect("pulled arm should carry a score");
    // total_pulls = 3: horizon 4, ilog2 = 2; ratio = 2 * 10^12; isqrt = 1_414_213.
    assert_eq!(score.mean_q, 50 * UCB_SCALE_Q);
    assert_eq!(score.root_q, 1_414_213);
    // 3_000_000 * 1_414_213 / 10^6 = 4_242_639.
    assert_eq!(score.exploration_q, 4_242_639);
}

#[test]
fn exact_score_ties_break_by_seeded_uniform_draw() {
    let mut winners = std::collections::BTreeSet::new();
    for seed in 0..16_u64 {
        let mut selector = ucb_selector();
        credit(&mut selector, "a", 1, 25);
        credit(&mut selector, "b", 1, 25);
        credit(&mut selector, "c", 1, 25);
        let winner = selected_evidence(&mut selector, seed)
            .selected_action()
            .operator_id
            .as_str()
            .to_owned();

        // The tied winner must replay identically for the same seed and state.
        let mut replay = ucb_selector();
        credit(&mut replay, "a", 1, 25);
        credit(&mut replay, "b", 1, 25);
        credit(&mut replay, "c", 1, 25);
        assert_eq!(
            selected_evidence(&mut replay, seed)
                .selected_action()
                .operator_id
                .as_str(),
            winner,
            "seeded tie-break must be reproducible per seed"
        );
        winners.insert(winner);
    }
    assert!(
        winners.len() > 1,
        "seeded tie-break must vary across seeds, got only {winners:?}"
    );
}

#[test]
fn deterministic_replay_repeats_the_same_selection() {
    let mut left = ucb_selector();
    let mut right = ucb_selector();
    for selector in [&mut left, &mut right] {
        credit(selector, "a", 3, 5);
        credit(selector, "b", 2, 40);
        credit(selector, "c", 1, 20);
    }
    for seed in [7_u64, 17, 31, 47, 73] {
        assert_eq!(
            selected_evidence(&mut left, seed).selected_action(),
            selected_evidence(&mut right, seed).selected_action(),
            "identical arm state must select identically regardless of seed"
        );
    }
}

#[test]
fn ineligible_arms_retain_history_but_leave_the_decision() {
    let mut selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::Ucb {
            config: UcbConfig::robust_default(),
        },
    )
    .with_reward_update_source(OperatorRewardUpdateSource::LedgerSummary)
    .expect("ledger-summary source should be accepted")
    .with_slot(ucb_slot("a", true))
    .expect("slot a should register")
    .with_slot(ucb_slot("b", false))
    .expect("slot b should register")
    .with_slot(ucb_slot("c", true))
    .expect("slot c should register");
    credit(&mut selector, "a", 1, 10);
    credit(&mut selector, "b", 1, 500);
    credit(&mut selector, "c", 1, 20);

    // op:b has the top score, gets invoked first, yields nothing, and drops
    // out; the retry decision must select op:c from the remaining arms.
    let evidence = selected_evidence(&mut selector, 7);
    assert_eq!(evidence.selected_action().operator_id.as_str(), "op:c");
    assert_eq!(evidence.eligible_count, 2);
    let b_row = evidence
        .records
        .iter()
        .find(|record| record.operator_id.as_str() == "op:b")
        .expect("op:b record should be present");
    assert!(
        !b_row.eligibility.is_eligible(),
        "op:b should be recorded ineligible after yielding no neighborhood"
    );
    let b_arm = b_row.ucb.expect("ineligible arm should retain its history");
    assert_eq!(b_arm.pulls, 1);
    assert_eq!(b_arm.reward_sum, 500);
}

#[test]
fn duplicate_and_regressed_summaries_leave_arm_state_inert() {
    let mut selector = ucb_selector();
    credit(&mut selector, "a", 2, 10);
    credit(&mut selector, "b", 1, 50);
    credit(&mut selector, "c", 1, 20);

    assert_eq!(
        selector.observe_reward_summary(&cumulative_summary("destroy:a", 2, 10)),
        OperatorRewardSummaryObservation::DuplicateOrNoDelta,
        "replaying the same cumulative watermark must be inert"
    );
    assert_eq!(
        selector.observe_reward_summary(&cumulative_summary("destroy:a", 1, 5)),
        OperatorRewardSummaryObservation::StaleOrRegressed,
        "regressed cumulative event counts must be typed and inert"
    );
    let evidence = selected_evidence(&mut selector, 7);
    let a_row = evidence
        .records
        .iter()
        .find(|record| record.operator_id.as_str() == "op:a")
        .expect("op:a record should be present");
    let a_arm = a_row.ucb.expect("arm evidence should be present");
    assert_eq!(a_arm.pulls, 2, "inert summaries must not add pulls");
    assert_eq!(a_arm.reward_sum, 10, "inert summaries must not add reward");
}

#[test]
fn ucb_selectors_default_to_ledger_summary_and_reject_other_sources() {
    let selector = LnsOperatorSelector::<()>::new(
        "portfolio",
        OperatorSelectionPolicy::Ucb {
            config: UcbConfig::robust_default(),
        },
    );
    assert_eq!(
        selector.reward_update_source(),
        OperatorRewardUpdateSource::LedgerSummary,
        "UCB selectors must default to ledger-summary accounting"
    );
    for rejected in [
        OperatorRewardUpdateSource::ImmediateFeedback,
        OperatorRewardUpdateSource::Disabled,
    ] {
        let rejecting_selector = LnsOperatorSelector::<()>::new(
            "portfolio",
            OperatorSelectionPolicy::Ucb {
                config: UcbConfig::robust_default(),
            },
        );
        let Err(error) = rejecting_selector.with_reward_update_source(rejected) else {
            panic!("UCB must reject non-ledger reward sources");
        };
        assert_eq!(
            error,
            OperatorSelectionConfigError::UcbRequiresLedgerSummary {
                configured: rejected,
            }
        );
    }
}

#[test]
fn internal_ledger_accrues_arm_pulls_from_iteration_feedback_alone() {
    let mut selector = ucb_selector();

    // Cold start picks a seeded first arm; the orchestrator-style feedback
    // call must credit its arm through the internal ledger with no external
    // summary driver.
    let selected = selector
        .select(&(), 0, 7)
        .expect("selector should produce a neighborhood");
    let first_id = selected
        .operator_selection
        .as_ref()
        .expect("evidence")
        .selected_action()
        .operator_id
        .as_str()
        .to_owned();
    selector.feedback(&iteration_feedback(selected));

    let evidence = selected_evidence(&mut selector, 7);
    assert_ne!(
        evidence.selected_action().operator_id.as_str(),
        first_id,
        "after the first arm is credited one pull, cold start must move on"
    );
    let first_row = evidence
        .records
        .iter()
        .find(|record| record.operator_id.as_str() == first_id)
        .expect("first-selected record");
    let first_arm = first_row.ucb.expect("arm evidence");
    assert_eq!(
        first_arm.pulls, 1,
        "internal ledger must credit exactly one pull"
    );
    assert!(
        first_arm.reward_sum > 0,
        "accepted improvement must credit positive reward"
    );

    // Replaying the same feedback iteration produces duplicate cumulative
    // summaries, which the watermark must keep inert.
    let replay = selector
        .select(&(), 1, 7)
        .expect("selector should produce a neighborhood");
    selector.feedback(&iteration_feedback(replay));
    let replayed_evidence = selected_evidence(&mut selector, 7);
    let replayed_arm = replayed_evidence
        .records
        .iter()
        .find(|record| record.operator_id.as_str() == first_id)
        .expect("first-selected record")
        .ucb
        .expect("arm evidence");
    assert_eq!(
        replayed_arm.pulls, 1,
        "duplicate iteration summaries must not re-credit the first arm"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    /// Forced exploration is a seed-derived permutation walk for ANY
    /// threshold: with prompt crediting, every arm is pulled exactly
    /// `min_pulls` times before any arm is scored, and the walk replays
    /// identically for the same seed.
    #[test]
    fn cold_start_completes_every_arm_for_any_seed_and_threshold(
        seed in any::<u64>(),
        min_pulls in 1_u64..=4,
    ) {
        let mut selector = ucb_selector_with_config(min_pulls_config(min_pulls));
        let order = cold_start_visit_order(&mut selector, seed, min_pulls);
        for arm in ["op:a", "op:b", "op:c"] {
            let visits =
                u64::try_from(order.iter().filter(|seen| seen.as_str() == arm).count())
                    .expect("visit count fits u64");
            prop_assert_eq!(
                visits,
                min_pulls,
                "arm {} must be pulled exactly {} times in {:?}",
                arm,
                min_pulls,
                &order
            );
        }
        let mut replay = ucb_selector_with_config(min_pulls_config(min_pulls));
        prop_assert_eq!(cold_start_visit_order(&mut replay, seed, min_pulls), order);
    }
}
