// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Selector-level integration tests for the `dirichlet-ts/v1` live policy.
//!
//! These drive real feedback through [`LnsOperatorSelector`] and assert that
//! (a) per-class posterior counts credit through the immediate-feedback path,
//! (b) the whole select/feedback loop replays deterministically per seed, and
//! (c) the immediate-feedback reward-source contract is enforced fail-closed.

#![cfg(not(target_arch = "wasm32"))]
#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "integration tests assert on fixtures that are valid by construction"
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;
#[path = "support/lns_repair_status.rs"]
mod lns_repair_status_fixture;
use lns_repair_status_fixture::built_status;

use std::num::NonZeroU64;

use constraint_solver_core::{
    DestroyOperatorKind, DirichletClassPriors, DirichletPriorTable, DirichletTsConfig, EntityId,
    LnsArchiveFeedback, LnsBuiltRepairStatus, LnsOperatorAction, LnsOperatorSelector, Neighborhood,
    NeighborhoodFeedback, NeighborhoodOutcomeKind, NeighborhoodSelector,
    OperatorRewardUpdateSource, OperatorSelectionConfigError, OperatorSelectionPolicy,
    OperatorSelectionSlot, PRIOR_MILLI_PER_COUNT, ScoreDelta, UCB_COUNT_SCALE_Q32,
};

#[derive(Clone, Debug)]
struct ChildSelector {
    name: &'static str,
}

impl NeighborhoodSelector<()> for ChildSelector {
    fn selector_id(&self) -> &str {
        self.name
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        Some(Neighborhood::new(
            self.name,
            vec![EntityId::from("entity:focus")],
        ))
    }
}

fn slot(id: &'static str) -> OperatorSelectionSlot<()> {
    OperatorSelectionSlot::new(
        LnsOperatorAction::new(
            format!("op:{id}"),
            DestroyOperatorKind::domain(format!("destroy:{id}")),
        ),
        ChildSelector { name: id },
    )
    .expect("slot should be valid")
}

fn dirichlet_selector(config: DirichletTsConfig) -> LnsOperatorSelector<()> {
    LnsOperatorSelector::new("portfolio", OperatorSelectionPolicy::DirichletTs { config })
        .with_slot(slot("c"))
        .expect("slot c should register")
        .with_slot(slot("a"))
        .expect("slot a should register")
        .with_slot(slot("b"))
        .expect("slot b should register")
}

const fn decay_off_config() -> DirichletTsConfig {
    DirichletTsConfig {
        cold_start_min_pulls: NonZeroU64::MIN,
        decay_half_life_decisions: None,
        class_priors: None,
    }
}

fn feedback_for(
    neighborhood: Neighborhood,
    outcome: NeighborhoodOutcomeKind,
    iteration: u64,
) -> NeighborhoodFeedback {
    let before = normalized_score(5, 0);
    let after = normalized_score(4, 0);
    NeighborhoodFeedback {
        iteration,
        budget_iterations: 64,
        remaining_iterations: 64 - iteration,
        neighborhood,
        outcome,
        repair_status: built_status(LnsBuiltRepairStatus::Repaired),
        pre_repair_score: before.clone(),
        post_apply_score: Some(after.clone()),
        score_delta: Some(ScoreDelta::between(&before, &after).expect("matching schemas")),
        score_delta_error: None,
        best_score: after,
        candidate_count: 1,
        selected_candidate_id: None,
        representative_candidate_id: None,
        archive: LnsArchiveFeedback::default(),
        failure_explanation: None,
    }
}

/// Canonical index of each outcome class inside the frozen `dirichlet-ts/v1`
/// class order (see `DIRICHLET_TS_CLASSES`).
const NEW_GLOBAL_BEST_INDEX: usize = 0;
const TIMEOUT_INDEX: usize = 8;

#[test]
fn feedback_credits_the_selected_arm_per_outcome_class() {
    let mut selector = dirichlet_selector(decay_off_config());
    // Drive one decision, then credit the selected arm a `Timeout` outcome.
    let neighborhood = selector
        .select(&(), 0, 0x0051_eed1)
        .expect("selector yields a neighborhood");
    let evidence = neighborhood
        .operator_selection
        .clone()
        .expect("evidence attached");
    let selected_id = evidence.selected_action().operator_id.as_str().to_owned();
    selector.feedback(&feedback_for(
        neighborhood,
        NeighborhoodOutcomeKind::Timeout,
        0,
    ));

    let credited = selector
        .dirichlet_arm_state(&selected_id)
        .expect("selected arm has posterior state");
    assert_eq!(
        credited.counts_q32[TIMEOUT_INDEX], UCB_COUNT_SCALE_Q32,
        "one Timeout outcome adds exactly one Q32 unit to the Timeout class"
    );
    assert_eq!(
        credited.counts_q32[NEW_GLOBAL_BEST_INDEX], 0,
        "an unrelated class must stay at the undecayed prior (zero decayed count)"
    );
    assert_eq!(
        credited.lifetime_pulls(),
        1,
        "the forced-pull count advances once per credited outcome"
    );

    // Every other arm keeps a pristine posterior.
    for other in ["op:a", "op:b", "op:c"] {
        if other == selected_id {
            continue;
        }
        let state = selector
            .dirichlet_arm_state(other)
            .expect("registered arm exposes state");
        assert_eq!(
            state.counts_q32, [0_u64; 9],
            "uncredited arm {other} keeps every class at the prior"
        );
        assert_eq!(state.lifetime_pulls(), 0);
    }
}

#[test]
fn distinct_outcome_classes_credit_distinct_alpha_slots() {
    let mut selector = dirichlet_selector(decay_off_config());
    // One decision fixes the credited arm; feeding two different outcome
    // classes for that same neighborhood must land in two distinct slots.
    let neighborhood = selector
        .select(&(), 0, 0x00a1_b2c3)
        .expect("selector yields a neighborhood");
    let selected_id = neighborhood
        .operator_selection
        .clone()
        .expect("evidence attached")
        .selected_action()
        .operator_id
        .as_str()
        .to_owned();
    selector.feedback(&feedback_for(
        neighborhood.clone(),
        NeighborhoodOutcomeKind::NewBest,
        0,
    ));
    selector.feedback(&feedback_for(
        neighborhood,
        NeighborhoodOutcomeKind::Timeout,
        1,
    ));
    let state = selector
        .dirichlet_arm_state(&selected_id)
        .expect("arm state present");
    assert_eq!(state.counts_q32[NEW_GLOBAL_BEST_INDEX], UCB_COUNT_SCALE_Q32);
    assert_eq!(state.counts_q32[TIMEOUT_INDEX], UCB_COUNT_SCALE_Q32);
    assert_eq!(state.lifetime_pulls(), 2);
}

#[test]
fn select_and_feedback_loop_replays_deterministically() {
    type Trace = Vec<(String, Option<(i128, i128)>)>;
    let run = |seed: u64| -> Trace {
        let mut selector = dirichlet_selector(decay_off_config());
        let mut trace = Trace::new();
        for iteration in 0..12_u64 {
            let neighborhood = selector
                .select(&(), iteration, seed)
                .expect("selector yields a neighborhood");
            let evidence = neighborhood
                .operator_selection
                .clone()
                .expect("evidence attached");
            let selected_index =
                usize::try_from(evidence.selected_record_index).expect("in-memory portfolio index");
            let selected = &evidence.records[selected_index];
            // Early decisions are cold-start (no sampling), so the per-arm
            // sample is absent; later decisions carry the sampled pair.
            let sample = selected.dirichlet.map(|pair| (pair.num, pair.den));
            trace.push((selected.operator_id.as_str().to_owned(), sample));
            let outcome = if iteration & 1 == 0 {
                NeighborhoodOutcomeKind::AcceptedImprovement
            } else {
                NeighborhoodOutcomeKind::Rejected
            };
            selector.feedback(&feedback_for(neighborhood, outcome, iteration));
        }
        trace
    };
    let first = run(0x9e37_79b9);
    assert_eq!(
        first.len(),
        12,
        "the driven trace has one row per iteration"
    );
    assert!(
        first.iter().any(|(_id, sample)| sample.is_some()),
        "past cold start at least one decision samples the posterior"
    );
    assert_eq!(
        first,
        run(0x9e37_79b9),
        "identical seeds replay identical selections and sampled pairs"
    );
}

#[test]
fn dirichlet_ts_rejects_non_immediate_feedback_sources() {
    for source in [
        OperatorRewardUpdateSource::LedgerSummary,
        OperatorRewardUpdateSource::Disabled,
    ] {
        let result = LnsOperatorSelector::<()>::new(
            "portfolio",
            OperatorSelectionPolicy::DirichletTs {
                config: decay_off_config(),
            },
        )
        .with_reward_update_source(source);
        assert!(
            matches!(
                result,
                Err(OperatorSelectionConfigError::DirichletTsRequiresImmediateFeedback { .. })
            ),
            "dirichlet-ts must reject the {source:?} reward source"
        );
    }
}

/// Regression for a defect where priors were applied
/// to every slot identically, so no configuration could express "operator X
/// tends to be better".
///
/// This asserts the arms **disagree**, which is the whole point. Against the
/// pre-fix selector -- which passed one `DirichletClassPriors` to every
/// `with_slot` -- both arms were seeded byte-identically and this fails.
///
/// It deliberately does not merely assert "the hinted arm is non-zero": a
/// selector that seeded *every* arm would pass that. The unhinted arms must be
/// untouched for the prior to mean anything.
#[test]
fn a_prior_seeds_only_the_destroy_family_it_names() {
    let mut milli = [0_u64; 9];
    milli[NEW_GLOBAL_BEST_INDEX] = PRIOR_MILLI_PER_COUNT;
    let hint = DirichletClassPriors::new(milli).expect("one count is within the cap");

    let selector = dirichlet_selector(DirichletTsConfig {
        class_priors: Some(DirichletPriorTable::uniform().with_family("destroy:a", hint)),
        ..decay_off_config()
    });

    let hinted = selector
        .dirichlet_arm_state("op:a")
        .expect("slot a is registered");
    assert_eq!(
        hinted.counts_q32[NEW_GLOBAL_BEST_INDEX], UCB_COUNT_SCALE_Q32,
        "the named family must be born having seen one NewGlobalBest"
    );

    for unhinted in ["op:b", "op:c"] {
        let state = selector
            .dirichlet_arm_state(unhinted)
            .expect("slot is registered");
        assert_eq!(
            state.counts_q32, [0_u64; 9],
            "{unhinted} names no prior, so it must start empty -- a prior that \
             seeds every arm cannot express a preference between arms"
        );
    }
}

/// The fallback tier, pinned **across the registration seam** rather than only
/// in the table's own unit tests.
///
/// Raised by review: a slot that bypassed the table's lookup and substituted a
/// zero prior on a miss would pass every other test here, every table unit test,
/// and the discovery fixture -- while silently discarding a configured non-zero
/// `default` for every unlisted runtime arm. Nothing else exercises a table
/// whose entries all miss.
#[test]
fn a_default_prior_reaches_every_arm_that_names_no_more_specific_tier() {
    let mut milli = [0_u64; 9];
    milli[NEW_GLOBAL_BEST_INDEX] = PRIOR_MILLI_PER_COUNT;
    let fallback = DirichletClassPriors::new(milli).expect("one count is within the cap");

    // Every listed key deliberately misses every registered slot (a/b/c), so the
    // default is the only thing that can seed them.
    let selector = dirichlet_selector(DirichletTsConfig {
        class_priors: Some(
            DirichletPriorTable::uniform()
                .with_default(fallback)
                .with_family("destroy:not-registered", DirichletClassPriors::uniform())
                .with_operator("op:not-registered", DirichletClassPriors::uniform()),
        ),
        ..decay_off_config()
    });

    for id in ["op:a", "op:b", "op:c"] {
        let state = selector
            .dirichlet_arm_state(id)
            .expect("slot is registered");
        assert_eq!(
            state.counts_q32[NEW_GLOBAL_BEST_INDEX], UCB_COUNT_SCALE_Q32,
            "{id} matches no listed tier, so the default must seed it"
        );
    }
}

/// The operator tier, end-to-end: two slots sharing a destroy family and
/// differing only in repair config must be able to disagree.
///
/// This is the case family-only keying could not represent at all, and it fails
/// against the family-keyed selector.
#[test]
fn two_slots_in_one_destroy_family_can_carry_different_priors() {
    let mut milli = [0_u64; 9];
    milli[NEW_GLOBAL_BEST_INDEX] = PRIOR_MILLI_PER_COUNT;
    let favoured = DirichletClassPriors::new(milli).expect("one count is within the cap");

    let mut first = LnsOperatorAction::new(
        "op:compound-a",
        DestroyOperatorKind::domain("destroy:compound"),
    );
    first.repair_config_id = "repair-config:a".into();
    let mut second = LnsOperatorAction::new(
        "op:compound-b",
        DestroyOperatorKind::domain("destroy:compound"),
    );
    second.repair_config_id = "repair-config:b".into();

    let selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::DirichletTs {
            config: DirichletTsConfig {
                class_priors: Some(
                    DirichletPriorTable::uniform().with_operator("op:compound-a", favoured),
                ),
                ..decay_off_config()
            },
        },
    )
    .with_slot(
        OperatorSelectionSlot::new(first, ChildSelector { name: "compound-a" })
            .expect("slot should be valid"),
    )
    .expect("slot compound-a should register")
    .with_slot(
        OperatorSelectionSlot::new(second, ChildSelector { name: "compound-b" })
            .expect("slot should be valid"),
    )
    .expect("slot compound-b should register");

    assert_eq!(
        selector
            .dirichlet_arm_state("op:compound-a")
            .expect("registered")
            .counts_q32[NEW_GLOBAL_BEST_INDEX],
        UCB_COUNT_SCALE_Q32,
        "the named operator carries the prior"
    );
    assert_eq!(
        selector
            .dirichlet_arm_state("op:compound-b")
            .expect("registered")
            .counts_q32,
        [0_u64; 9],
        "its family sibling names no prior -- keying on the destroy family alone \
         could not tell these two apart"
    );
}

/// The bit-identical-default claim, at the selector rather than the arm: a
/// table that asserts nothing must leave every arm exactly as no table does.
#[test]
fn a_table_asserting_nothing_leaves_every_arm_bit_identical() {
    let seeded = dirichlet_selector(DirichletTsConfig {
        class_priors: Some(DirichletPriorTable::uniform()),
        ..decay_off_config()
    });
    let unseeded = dirichlet_selector(decay_off_config());

    for id in ["op:a", "op:b", "op:c"] {
        assert_eq!(
            seeded
                .dirichlet_arm_state(id)
                .expect("slot is registered")
                .counts_q32,
            unseeded
                .dirichlet_arm_state(id)
                .expect("slot is registered")
                .counts_q32,
            "{id} must be bit-identical with and without an empty table"
        );
    }
}
