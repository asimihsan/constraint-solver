// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared three-arm UCB portfolio fixture for seeded-selection tests.

#![allow(
    clippy::duplicate_mod,
    clippy::expect_used,
    dead_code,
    unreachable_pub,
    reason = "path-imported test support shares fixtures that are valid by construction"
)]

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::num::NonZeroU64;

use constraint_solver_core::{
    DEFAULT_UCB_COEFFICIENT_PPM, DestroyOperatorKind, EntityId, LnsBuiltRepairStatus,
    LnsOperatorAction, LnsOperatorSelector, LnsRepairStatus, Neighborhood, NeighborhoodFeedback,
    NeighborhoodOutcomeKind, NeighborhoodSelector, OperatorCreditAssignment, OperatorRewardSummary,
    OperatorRewardSummaryObservation, OperatorRewardUpdateSource, OperatorSelectionEvidence,
    OperatorSelectionPolicy, OperatorSelectionSlot, RepairSubproblem, RewardSegment, ScoreDelta,
    SelectorId, UcbConfig,
};

#[derive(Clone, Debug)]
pub struct ChildSelector {
    pub name: &'static str,
    pub yields: bool,
}

impl NeighborhoodSelector<()> for ChildSelector {
    fn selector_id(&self) -> &str {
        self.name
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        self.yields
            .then(|| Neighborhood::new(self.name, vec![EntityId::from("entity:focus")]))
    }
}

pub fn ucb_slot(id: &'static str, yields: bool) -> OperatorSelectionSlot<()> {
    OperatorSelectionSlot::new(
        LnsOperatorAction::new(
            format!("op:{id}"),
            DestroyOperatorKind::domain(format!("destroy:{id}")),
        ),
        ChildSelector { name: id, yields },
    )
    .expect("slot should be valid")
}

/// Three-arm selector with an explicit UCB config. Registration order
/// (c, a, b) deliberately differs from canonical identity order (a, b, c) so
/// ordering assertions cannot pass by accident.
pub fn ucb_selector_with_config(config: UcbConfig) -> LnsOperatorSelector<()> {
    LnsOperatorSelector::new("portfolio", OperatorSelectionPolicy::Ucb { config })
        .with_reward_update_source(OperatorRewardUpdateSource::LedgerSummary)
        .expect("ledger-summary source should be accepted")
        .with_slot(ucb_slot("c", true))
        .expect("slot c should register")
        .with_slot(ucb_slot("a", true))
        .expect("slot a should register")
        .with_slot(ucb_slot("b", true))
        .expect("slot b should register")
}

pub fn ucb_selector() -> LnsOperatorSelector<()> {
    ucb_selector_with_config(UcbConfig::robust_default())
}

/// Discounted (`integer-ucb-log2/v2`) config: default coefficient, one
/// forced pull, the given half-life, and epsilon floor.
pub const fn v2_config(half_life_decisions: u64, epsilon_floor_per_mille: u64) -> UcbConfig {
    UcbConfig {
        coefficient_ppm: DEFAULT_UCB_COEFFICIENT_PPM,
        cold_start_min_pulls: NonZeroU64::MIN,
        decay_half_life_decisions: NonZeroU64::new(half_life_decisions),
        epsilon_floor_per_mille,
    }
}

pub const fn min_pulls_config(cold_start_min_pulls: u64) -> UcbConfig {
    UcbConfig {
        coefficient_ppm: DEFAULT_UCB_COEFFICIENT_PPM,
        cold_start_min_pulls: match NonZeroU64::new(cold_start_min_pulls) {
            Some(pulls) => pulls,
            None => NonZeroU64::MIN,
        },
        decay_half_life_decisions: None,
        epsilon_floor_per_mille: 0,
    }
}

pub fn cumulative_summary(
    destroy_family: &str,
    event_count: u64,
    quality: i64,
) -> OperatorRewardSummary {
    OperatorRewardSummary {
        credit: OperatorCreditAssignment {
            selector_id: None,
            destroy_family: Some(SelectorId::from(destroy_family)),
            producer_sampler: None,
            size_bucket: None,
            destroy_severity: None,
            repair_mode: None,
            repair_operator_id: None,
            repair_config_id: None,
            repair_budget: None,
            requested_scope_entity_count: None,
            dirty_region_count: None,
            requested_repair_candidate_count: None,
        },
        event_count,
        repaired_event_count: event_count,
        sampled_not_repaired_event_count: 0,
        quality_reward_sum: quality,
        reliability_reward_sum: 0,
        current_segment: RewardSegment {
            index: 0,
            event_count,
            quality_reward_sum: quality,
            reliability_reward_sum: 0,
            smoothed_quality_reward: quality,
            smoothed_reliability_reward: 0,
        },
    }
}

pub fn selected_evidence(
    selector: &mut LnsOperatorSelector<()>,
    seed: u64,
) -> OperatorSelectionEvidence {
    selector
        .select(&(), 0, seed)
        .expect("selector should produce a neighborhood")
        .operator_selection
        .expect("operator evidence should be attached")
}

pub fn credit(selector: &mut LnsOperatorSelector<()>, id: &str, event_count: u64, quality: i64) {
    assert_eq!(
        selector.observe_reward_summary(&cumulative_summary(
            &format!("destroy:{id}"),
            event_count,
            quality,
        )),
        OperatorRewardSummaryObservation::Applied,
        "cumulative summary for {id} should apply"
    );
}

/// Runs one full forced-exploration phase (`3 * min_pulls` selections over
/// the three-arm portfolio), crediting each selected arm one pull promptly,
/// and returns the visited operator ids in selection order.
pub fn cold_start_visit_order(
    selector: &mut LnsOperatorSelector<()>,
    seed: u64,
    min_pulls: u64,
) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    for _round in 0_u64..3_u64.saturating_mul(min_pulls) {
        let evidence = selected_evidence(selector, seed);
        let id = evidence.selected_action().operator_id.as_str().to_owned();
        let arm = id.trim_start_matches("op:").to_owned();
        let pulls = u64::try_from(order.iter().filter(|seen| **seen == id).count())
            .expect("pull count fits u64");
        credit(
            selector,
            &arm,
            pulls + 1,
            i64::try_from(10 * (pulls + 1)).expect("quality fits i64"),
        );
        order.push(id);
    }
    order
}

pub fn iteration_feedback(neighborhood: Neighborhood) -> NeighborhoodFeedback {
    let before = normalized_score(5, 0);
    let after = normalized_score(4, 0);
    let subproblem = RepairSubproblem::new(
        "ucb-feedback",
        vec![EntityId::from("entity:focus")],
        before.clone(),
    );
    NeighborhoodFeedback {
        iteration: 0,
        budget_iterations: 10,
        remaining_iterations: 9,
        neighborhood,
        outcome: NeighborhoodOutcomeKind::AcceptedImprovement,
        repair_status: LnsRepairStatus::built(&subproblem, LnsBuiltRepairStatus::Repaired),
        pre_repair_score: before.clone(),
        post_apply_score: Some(after.clone()),
        score_delta: Some(ScoreDelta::between(&before, &after).expect("matching schemas")),
        score_delta_error: None,
        best_score: after,
        candidate_count: 1,
        selected_candidate_id: None,
        representative_candidate_id: None,
        archive: constraint_solver_core::LnsArchiveFeedback::default(),
        failure_explanation: None,
    }
}
