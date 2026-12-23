// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reward-authority and identity tests for LNS operator selection.

#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::{
    num::NonZeroU64,
    sync::{Arc, Mutex},
};

use constraint_solver_core::{
    DestroyOperatorKind, EntityId, LnsArchiveFeedback, LnsOperatorAction, LnsOperatorSelector,
    LnsRepairStatus, Neighborhood, NeighborhoodFeedback, NeighborhoodOutcomeKind,
    NeighborhoodSelector, OperatorCreditAssignment, OperatorRewardSummary,
    OperatorRewardSummaryObservation, OperatorRewardUpdateSource, OperatorSelectionPolicy,
    OperatorSelectionSlot, RewardSegment, ScoreDelta, SegmentedRouletteConfig, SelectorId,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug)]
struct CountingSelector {
    name: &'static str,
    feedback_count: Arc<Mutex<usize>>,
}

impl CountingSelector {
    fn new(name: &'static str) -> (Self, Arc<Mutex<usize>>) {
        let feedback_count = Arc::new(Mutex::new(0));
        (
            Self {
                name,
                feedback_count: Arc::clone(&feedback_count),
            },
            feedback_count,
        )
    }
}

impl NeighborhoodSelector<()> for CountingSelector {
    fn selector_id(&self) -> &str {
        self.name
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        Some(Neighborhood::new(self.name, vec![EntityId::from(FOCUS)]))
    }

    fn feedback(&mut self, _feedback: &NeighborhoodFeedback) {
        let mut count = self
            .feedback_count
            .lock()
            .expect("feedback count mutex should not be poisoned");
        *count = count.saturating_add(1);
    }
}

#[test]
fn immediate_feedback_mode_ignores_ledger_summaries() {
    let mut selector = selector(
        OperatorRewardUpdateSource::ImmediateFeedback,
        "op:authority",
    );
    assert_eq!(
        selector.reward_update_source(),
        OperatorRewardUpdateSource::ImmediateFeedback,
        "default helper should build an immediate-feedback selector"
    );
    let neighborhood = selector
        .select(&(), 0, 7)
        .expect("selector should produce a neighborhood");

    selector.feedback(&feedback(neighborhood, NeighborhoodOutcomeKind::NewBest, 0));
    let reaction = selector
        .latest_reaction("op:authority")
        .expect("immediate feedback should update segmented weight");
    let weight_after_feedback = selector.current_weight("op:authority");

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 500, 0, Some(1),)),
        OperatorRewardSummaryObservation::IgnoredSource {
            configured: OperatorRewardUpdateSource::ImmediateFeedback,
        },
        "immediate-feedback selectors must not also consume ledger summaries"
    );
    assert_eq!(
        selector.current_weight("op:authority"),
        weight_after_feedback,
        "ignored ledger summary must not change immediate-feedback weight"
    );
    assert_eq!(
        selector.latest_reaction("op:authority"),
        Some(reaction),
        "ignored ledger summary must not replace the last feedback reaction"
    );
}

#[test]
fn ledger_summary_mode_forwards_feedback_without_adaptive_update() {
    let (child, feedback_count) = CountingSelector::new("child:authority");
    let mut selector = selector_with_child(
        OperatorRewardUpdateSource::LedgerSummary,
        "op:authority",
        "destroy:authority",
        child,
    );
    let neighborhood = selector
        .select(&(), 0, 7)
        .expect("selector should produce a neighborhood");

    selector.feedback(&feedback(neighborhood, NeighborhoodOutcomeKind::NewBest, 0));

    assert_eq!(
        *feedback_count
            .lock()
            .expect("feedback count mutex should not be poisoned"),
        1,
        "ledger-summary mode should still forward feedback to the child selector"
    );
    assert_eq!(
        selector.current_weight("op:authority"),
        Some(1_000),
        "forwarded feedback must not update ledger-owned adaptive weights"
    );
    assert_eq!(
        selector.latest_reaction("op:authority"),
        None,
        "forwarded feedback must not create a reward reaction in ledger mode"
    );

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 50, 0, Some(1),)),
        OperatorRewardSummaryObservation::Applied,
        "ledger-summary mode should apply matching reward summaries"
    );
    assert!(
        selector.latest_reaction("op:authority").is_some(),
        "applied ledger summary should complete the configured one-event segment"
    );
}

#[test]
fn disabled_reward_mode_forwards_feedback_and_rejects_summary_updates() {
    let (child, feedback_count) = CountingSelector::new("child:disabled");
    let mut selector = selector_with_child(
        OperatorRewardUpdateSource::Disabled,
        "op:disabled",
        "destroy:disabled",
        child,
    );
    let neighborhood = selector
        .select(&(), 0, 7)
        .expect("selector should produce a neighborhood");

    selector.feedback(&feedback(neighborhood, NeighborhoodOutcomeKind::NewBest, 0));

    assert_eq!(
        *feedback_count
            .lock()
            .expect("feedback count mutex should not be poisoned"),
        1,
        "disabled reward mode should still forward feedback to child selectors"
    );
    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:disabled", 1, 50, 0, Some(1),)),
        OperatorRewardSummaryObservation::IgnoredSource {
            configured: OperatorRewardUpdateSource::Disabled,
        },
        "disabled reward mode should reject ledger summaries explicitly"
    );
    assert_eq!(
        selector.current_weight("op:disabled"),
        Some(1_000),
        "disabled reward mode must leave adaptive weights unchanged"
    );
    assert_eq!(
        selector.latest_reaction("op:disabled"),
        None,
        "disabled reward mode must not create reward reactions"
    );
}

#[test]
fn ledger_summary_deltas_are_keyed_by_full_credit_assignment() {
    let mut selector = selector(OperatorRewardUpdateSource::LedgerSummary, "op:authority");

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 10, 0, Some(1),)),
        OperatorRewardSummaryObservation::Applied,
        "first matching credit stream should apply its cumulative reward"
    );
    assert_eq!(
        selector
            .latest_reaction("op:authority")
            .expect("first credit stream should complete a segment")
            .segment
            .quality_reward_sum,
        10,
        "first credit stream should credit its full cumulative quality total"
    );

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 50, 0, Some(2),)),
        OperatorRewardSummaryObservation::Applied,
        "distinct matching credit stream should not subtract the first stream"
    );
    let second_reaction = selector
        .latest_reaction("op:authority")
        .expect("second credit stream should complete a segment");
    assert_eq!(
        second_reaction.segment.quality_reward_sum, 50,
        "second credit stream should be keyed independently"
    );

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 50, 0, Some(2),)),
        OperatorRewardSummaryObservation::DuplicateOrNoDelta,
        "repeated cumulative summary should be an explicit no-op"
    );
    assert_eq!(
        selector.latest_reaction("op:authority"),
        Some(second_reaction),
        "repeating the same cumulative summary should not add another delta"
    );
}

#[test]
fn ledger_summary_segment_index_is_authoritative() {
    let config = SegmentedRouletteConfig::builder()
        .segment_length(non_zero_u64(5))
        .build();
    let mut selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_reward_update_source(OperatorRewardUpdateSource::LedgerSummary)
    .expect("ledger-summary source should be accepted")
    .with_slot(slot("op:authority", "destroy:authority", "child:authority"))
    .expect("slot should be valid");

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 10, 7, Some(1),)),
        OperatorRewardSummaryObservation::Applied,
        "first ledger summary should apply and seed the ledger segment index"
    );
    assert_eq!(
        record_segment(&mut selector).index,
        7,
        "selector evidence should report the ledger-provided segment index"
    );

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 20, 3, Some(2),)),
        OperatorRewardSummaryObservation::Applied,
        "independent credit stream should be able to move to its ledger segment"
    );
    assert_eq!(
        record_segment(&mut selector).index,
        3,
        "ledger segment index should remain authoritative for summary ingestion"
    );
}

#[test]
fn portfolio_preserves_child_selector_identity() {
    let mut selector = selector(
        OperatorRewardUpdateSource::ImmediateFeedback,
        "op:authority",
    );
    let neighborhood = selector
        .select(&(), 0, 7)
        .expect("selector should produce a neighborhood");

    assert_eq!(
        neighborhood.selector_id,
        Some(SelectorId::from("child:authority")),
        "portfolio selection should preserve child selector identity"
    );
    assert_eq!(
        neighborhood
            .selected_operator_id()
            .map(constraint_solver_core::LnsOperatorId::as_str),
        Some("op:authority"),
        "selected operator ID should be available through a public projection"
    );
    assert_eq!(
        neighborhood
            .operator_selection
            .expect("operator evidence should be attached")
            .selected_action
            .operator_id
            .as_str(),
        "op:authority",
        "nested operator-selection evidence should retain selected action identity"
    );
}

#[test]
fn feedback_without_operator_evidence_does_not_fallback_to_selector_id() {
    let (child, feedback_count) = CountingSelector::new("child:legacy");
    let mut selector = selector_with_child(
        OperatorRewardUpdateSource::ImmediateFeedback,
        "op:legacy",
        "destroy:legacy",
        child,
    );
    let legacy =
        Neighborhood::new("legacy", vec![EntityId::from(FOCUS)]).with_selector_id("op:legacy");

    selector.feedback(&feedback(legacy, NeighborhoodOutcomeKind::NewBest, 0));

    assert_eq!(
        *feedback_count
            .lock()
            .expect("feedback count mutex should not be poisoned"),
        0,
        "selector_id-only feedback must not be reinterpreted as an operator action"
    );
    assert_eq!(
        selector.current_weight("op:legacy"),
        Some(1_000),
        "legacy selector_id-only feedback must not update adaptive weights"
    );
    assert_eq!(
        selector.latest_reaction("op:legacy"),
        None,
        "legacy selector_id-only feedback must not create a reward reaction"
    );
}

fn selector(
    source: OperatorRewardUpdateSource,
    action_id: &'static str,
) -> LnsOperatorSelector<()> {
    let (child, _feedback_count) = CountingSelector::new("child:authority");
    selector_with_child(source, action_id, "destroy:authority", child)
}

fn selector_with_child(
    source: OperatorRewardUpdateSource,
    action_id: &'static str,
    destroy_family: &'static str,
    child: CountingSelector,
) -> LnsOperatorSelector<()> {
    let config = SegmentedRouletteConfig::builder()
        .segment_length(non_zero_u64(1))
        .build();
    LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_reward_update_source(source)
    .expect("reward source should be accepted for segmented policies")
    .with_slot(
        OperatorSelectionSlot::new(
            LnsOperatorAction::new(action_id, DestroyOperatorKind::domain(destroy_family)),
            child,
        )
        .expect("slot should be valid"),
    )
    .expect("slot should be added")
}

fn slot(
    action_id: &'static str,
    destroy_family: &'static str,
    selector_name: &'static str,
) -> OperatorSelectionSlot<()> {
    let (child, _feedback_count) = CountingSelector::new(selector_name);
    OperatorSelectionSlot::new(
        LnsOperatorAction::new(action_id, DestroyOperatorKind::domain(destroy_family)),
        child,
    )
    .expect("slot should be valid")
}

fn record_segment(
    selector: &mut LnsOperatorSelector<()>,
) -> constraint_solver_core::OperatorSegmentEvidence {
    selector
        .select(&(), 0, 7)
        .expect("selector should produce a neighborhood")
        .operator_selection
        .expect("operator evidence should be attached")
        .records
        .into_iter()
        .find(|record| record.operator_id.as_str() == "op:authority")
        .expect("authority record should be present")
        .segment
}

fn feedback(
    neighborhood: Neighborhood,
    outcome: NeighborhoodOutcomeKind,
    iteration: u64,
) -> NeighborhoodFeedback {
    let before = normalized_score(5, 0);
    let after = if outcome.improves_current_score() {
        normalized_score(4, 0)
    } else {
        normalized_score(6, 0)
    };
    let subproblem = constraint_solver_core::RepairSubproblem::new(
        "operator-selection-reward-feedback",
        neighborhood.free_entities.clone(),
        before.clone(),
    );
    NeighborhoodFeedback {
        iteration,
        budget_iterations: 10,
        remaining_iterations: 10_u64.saturating_sub(iteration.saturating_add(1)),
        neighborhood,
        outcome: outcome.clone(),
        repair_status: if matches!(outcome, NeighborhoodOutcomeKind::Timeout) {
            LnsRepairStatus::built(
                &subproblem,
                constraint_solver_core::LnsBuiltRepairStatus::Timeout,
            )
        } else {
            LnsRepairStatus::built(
                &subproblem,
                constraint_solver_core::LnsBuiltRepairStatus::Repaired,
            )
        },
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

fn summary(
    destroy_family: &str,
    event_count: u64,
    quality: i64,
    segment_index: u64,
    requested_scope_entity_count: Option<usize>,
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
            requested_scope_entity_count,
            dirty_region_count: None,
            requested_repair_candidate_count: None,
        },
        event_count,
        repaired_event_count: event_count,
        sampled_not_repaired_event_count: 0,
        quality_reward_sum: quality,
        reliability_reward_sum: 0,
        current_segment: RewardSegment {
            index: segment_index,
            event_count,
            quality_reward_sum: quality,
            reliability_reward_sum: 0,
            smoothed_quality_reward: quality,
            smoothed_reliability_reward: 0,
        },
    }
}

const fn non_zero_u64(value: u64) -> NonZeroU64 {
    match NonZeroU64::new(value) {
        Some(non_zero) => non_zero,
        None => NonZeroU64::MIN,
    }
}
