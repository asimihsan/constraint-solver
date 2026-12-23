// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Edge-case tests for ledger-summary reward ingestion.

#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly and keep structural assertions dense"
)]

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::num::NonZeroU64;

use constraint_solver_core::{
    DestroyOperatorKind, EntityId, LnsBuiltRepairStatus, LnsOperatorAction, LnsOperatorSelector,
    LnsRepairStatus, Neighborhood, NeighborhoodFeedback, NeighborhoodOutcomeKind,
    NeighborhoodSelector, OperatorCreditAssignment, OperatorRewardLedger,
    OperatorRewardObservation, OperatorRewardSummary, OperatorRewardSummaryObservation,
    OperatorRewardUpdateSource, OperatorSegmentEvidence, OperatorSelectionDebugMode,
    OperatorSelectionPolicy, OperatorSelectionPolicyKind, OperatorSelectionSlot, RepairSubproblem,
    RewardSegment, RunMetadata, RunTier, ScoreDelta, SegmentedRouletteConfig, SelectorId,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug)]
struct NoopSelector {
    name: &'static str,
}

impl NeighborhoodSelector<()> for NoopSelector {
    fn selector_id(&self) -> &str {
        self.name
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        Some(Neighborhood::new(self.name, vec![EntityId::from(FOCUS)]))
    }
}

#[test]
fn ledger_summary_segment_correction_can_apply_without_reward_delta() {
    let mut selector = segmented_selector(5);

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 10, 2, Some(1),)),
        OperatorRewardSummaryObservation::Applied,
        "first summary should store the initial ledger segment"
    );
    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 10, 9, Some(1),)),
        OperatorRewardSummaryObservation::SegmentAdjusted,
        "same totals with a new ledger segment should adjust segment evidence"
    );
    assert_eq!(
        record_segment(&mut selector).index,
        9,
        "segment-only ledger correction should be visible in selection evidence"
    );
}

#[test]
fn regressed_cumulative_summary_does_not_reset_reward_watermark() {
    let mut selector = segmented_selector(1);

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 2, 100, 0, Some(1),)),
        OperatorRewardSummaryObservation::Applied,
        "initial cumulative summary should apply"
    );
    let reaction = selector
        .latest_reaction("op:authority")
        .expect("initial cumulative summary should complete at least one segment");

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 90, 0, Some(1),)),
        OperatorRewardSummaryObservation::StaleOrRegressed,
        "regressed cumulative event count should not replace the stored watermark"
    );
    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 2, 100, 0, Some(1),)),
        OperatorRewardSummaryObservation::DuplicateOrNoDelta,
        "replaying the prior high watermark after a stale row must not re-credit reward"
    );
    assert_eq!(
        selector.latest_reaction("op:authority"),
        Some(reaction),
        "stale rows and replays must not mutate the last reward reaction"
    );
}

#[test]
fn ledger_summary_mode_rejects_non_adaptive_policies() {
    let mut selector = LnsOperatorSelector::static_weighted("portfolio")
        .with_reward_update_source(OperatorRewardUpdateSource::LedgerSummary)
        .expect("ledger-summary source should be accepted")
        .with_slot(slot())
        .expect("slot should be valid");

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 50, 0, Some(1),)),
        OperatorRewardSummaryObservation::IgnoredPolicy {
            policy: OperatorSelectionPolicyKind::StaticWeighted,
        },
        "ledger summaries must not report success for non-adaptive policies"
    );
    assert_eq!(
        selector.current_weight("op:authority"),
        Some(1_000),
        "ignored non-adaptive summary must leave the slot weight unchanged"
    );
    assert_eq!(
        selector.latest_reaction("op:authority"),
        None,
        "ignored non-adaptive summary must not create a reaction"
    );
}

#[test]
fn ledger_summary_mode_respects_effective_debug_policy() {
    let mut selector =
        segmented_selector(1).with_debug_mode(OperatorSelectionDebugMode::ForceStaticWeighted);

    assert_eq!(
        selector.observe_reward_summary(&summary("destroy:authority", 1, 50, 0, Some(1),)),
        OperatorRewardSummaryObservation::IgnoredPolicy {
            policy: OperatorSelectionPolicyKind::StaticWeighted,
        },
        "ledger summaries must respect effective debug policy overrides"
    );
    assert_eq!(
        selector.current_weight("op:authority"),
        Some(1_000),
        "debug-forced non-adaptive summary must leave the slot weight unchanged"
    );
    assert_eq!(
        selector.latest_reaction("op:authority"),
        None,
        "debug-forced non-adaptive summary must not create a reaction"
    );
}

#[test]
fn ledger_summary_selector_filter_uses_operator_selector_identity() {
    let mut selector = segmented_selector(1);
    let selected = selector
        .select(&(), 0, 7)
        .expect("selector should produce a neighborhood");
    assert_eq!(
        selected.selector_id.as_ref().map(SelectorId::as_str),
        Some("child:authority"),
        "neighborhood selector_id should remain the child selector identity"
    );
    let mut ledger = OperatorRewardLedger::new();
    ledger.record_feedback(
        OperatorRewardObservation::new(run_metadata()),
        &feedback(selected, NeighborhoodOutcomeKind::AcceptedImprovement),
    );

    let summary = ledger
        .summaries_for_selector("portfolio")
        .next()
        .expect("ledger should emit a portfolio-scoped summary");
    assert_eq!(
        summary.credit.selector_id.as_ref().map(SelectorId::as_str),
        Some("portfolio"),
        "ledger credit should join on the operator selector identity"
    );
    assert_eq!(
        summary
            .credit
            .destroy_family
            .as_ref()
            .map(SelectorId::as_str),
        Some("destroy:authority"),
        "ledger credit should retain selected operator destroy-family identity"
    );
    assert_eq!(
        selector.observe_reward_summary(summary),
        OperatorRewardSummaryObservation::Applied,
        "portfolio-scoped ledger summary should update the matching action"
    );
}

fn segmented_selector(segment_length: u64) -> LnsOperatorSelector<()> {
    let config = SegmentedRouletteConfig::builder()
        .segment_length(non_zero_u64(segment_length))
        .build();
    LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_reward_update_source(OperatorRewardUpdateSource::LedgerSummary)
    .expect("ledger-summary source should be accepted")
    .with_slot(slot())
    .expect("slot should be valid")
}

fn slot() -> OperatorSelectionSlot<()> {
    OperatorSelectionSlot::new(
        LnsOperatorAction::new(
            "op:authority",
            DestroyOperatorKind::domain("destroy:authority"),
        ),
        NoopSelector {
            name: "child:authority",
        },
    )
    .expect("slot should be valid")
}

fn record_segment(selector: &mut LnsOperatorSelector<()>) -> OperatorSegmentEvidence {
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

fn feedback(neighborhood: Neighborhood, outcome: NeighborhoodOutcomeKind) -> NeighborhoodFeedback {
    let before = normalized_score(5, 0);
    let after = if outcome.improves_current_score() {
        normalized_score(4, 0)
    } else {
        normalized_score(6, 0)
    };
    let subproblem = RepairSubproblem::new(
        "reward-summary-feedback",
        vec![EntityId::from(FOCUS)],
        before.clone(),
    );
    NeighborhoodFeedback {
        iteration: 0,
        budget_iterations: 10,
        remaining_iterations: 9,
        neighborhood,
        outcome,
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

fn run_metadata() -> RunMetadata {
    RunMetadata::new(
        "lns-operator-selection-summary-edges",
        "selector",
        "hash:operator-selection-summary-edges",
        7,
        RunTier::Dev,
    )
}

const fn non_zero_u64(value: u64) -> NonZeroU64 {
    match NonZeroU64::new(value) {
        Some(non_zero) => non_zero,
        None => NonZeroU64::MIN,
    }
}
