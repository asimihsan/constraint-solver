// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reward-summary ingestion tests for LNS operator selection.

use std::num::NonZeroU64;

use constraint_solver_core::{
    DestroyOperatorKind, EntityId, LnsOperatorAction, LnsOperatorSelector, Neighborhood,
    NeighborhoodSelector, OperatorCreditAssignment, OperatorRewardSummary,
    OperatorRewardSummaryObservation, OperatorRewardUpdateSource, OperatorSelectionPolicy,
    OperatorSelectionSlot, RewardSegment, SegmentedRouletteConfig, SelectorId,
};

const FOCUS: &str = "entity:focus";

#[derive(Clone, Debug, Eq, PartialEq)]
struct StringSelector {
    name: String,
}

impl NeighborhoodSelector<()> for StringSelector {
    fn selector_id(&self) -> &str {
        &self.name
    }

    fn select(&mut self, _problem: &(), _iteration: u64, _seed: u64) -> Option<Neighborhood> {
        Some(Neighborhood::new(
            self.name.clone(),
            vec![EntityId::from(FOCUS)],
        ))
    }
}

#[test]
fn batched_reward_summary_carries_across_selector_segments() {
    let config = SegmentedRouletteConfig::builder()
        .segment_length(non_zero_u64(2))
        .build();
    let mut selector = LnsOperatorSelector::new(
        "portfolio",
        OperatorSelectionPolicy::SegmentedRoulette { config },
    )
    .with_reward_update_source(OperatorRewardUpdateSource::LedgerSummary)
    .expect("ledger-summary source should be accepted")
    .with_slot(
        OperatorSelectionSlot::new(
            LnsOperatorAction::new("op:batched", DestroyOperatorKind::domain("destroy:batched")),
            StringSelector {
                name: "batched".to_owned(),
            },
        )
        .expect("slot should be valid"),
    )
    .expect("slot should be added");

    assert_eq!(
        selector.observe_reward_summary(&summary(
            "destroy:batched",
            5,
            50,
            RewardSegment {
                index: 7,
                event_count: 3,
                quality_reward_sum: 30,
                reliability_reward_sum: 6,
                smoothed_quality_reward: 28,
                smoothed_reliability_reward: 5,
            },
        )),
        OperatorRewardSummaryObservation::Applied,
        "batched ledger summary should apply to the matching action"
    );
    let reaction = selector
        .latest_reaction("op:batched")
        .expect("batched summary should complete at least one segment");
    assert_eq!(reaction.segment.index, 7);
    assert_eq!(reaction.segment.event_count, 3);
    assert_eq!(reaction.segment.quality_reward_sum, 30);
    assert_eq!(reaction.segment.reliability_reward_sum, 6);

    let neighborhood = selector
        .select(&(), 0, 7)
        .expect("selector should still produce a neighborhood");
    let record = neighborhood
        .operator_selection
        .expect("selection evidence should be attached")
        .records
        .into_iter()
        .find(|record| record.operator_id.as_str() == "op:batched")
        .expect("selected action record should be present");
    assert_eq!(record.segment.index, 7);
    assert_eq!(record.segment.event_count, 3);
    assert_eq!(record.segment.quality_reward_sum, 30);
    assert_eq!(record.segment.reliability_reward_sum, 6);
}

fn summary(
    destroy_family: &str,
    event_count: u64,
    quality: i64,
    current_segment: RewardSegment,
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
        current_segment,
    }
}

const fn non_zero_u64(value: u64) -> NonZeroU64 {
    match NonZeroU64::new(value) {
        Some(non_zero) => non_zero,
        None => NonZeroU64::MIN,
    }
}
