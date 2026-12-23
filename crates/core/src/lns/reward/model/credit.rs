// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Operator credit-assignment keys.

use serde::{Deserialize, Serialize};

use crate::{CpSolveBudget, RepairConfigId, RepairMode, RepairOperatorId, SelectorId};

use super::super::super::{
    DestroyOperatorKind, DestroySeverity, LnsOperatorAction, Neighborhood, NeighborhoodFeedback,
    NeighborhoodSamplingRecord, NeighborhoodSizeBucket, OperatorSelectionEvidence,
};

/// Credit-assignment key used to aggregate rewards by generic operator shape.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct OperatorCreditAssignment {
    /// Selector that selected the final neighborhood.
    pub selector_id: Option<SelectorId>,
    /// Destroy/operator family that generated the sample.
    pub destroy_family: Option<SelectorId>,
    /// Sampler that produced the sample.
    pub producer_sampler: Option<SelectorId>,
    /// Coarse size bucket.
    pub size_bucket: Option<NeighborhoodSizeBucket>,
    /// Coarse destroy severity.
    pub destroy_severity: Option<DestroySeverity>,
    /// Requested repair mode.
    pub repair_mode: Option<RepairMode>,
    /// Solver-neutral repair operator family.
    pub repair_operator_id: Option<RepairOperatorId>,
    /// Solver-neutral repair configuration.
    pub repair_config_id: Option<RepairConfigId>,
    /// Requested repair budget.
    pub repair_budget: Option<CpSolveBudget>,
    /// Number of entities requested by the selected neighborhood (not the
    /// realized validated repair scope).
    pub requested_scope_entity_count: Option<usize>,
    /// Number of dirty regions.
    pub dirty_region_count: Option<usize>,
    /// Requested repair-candidate pool count.
    pub requested_repair_candidate_count: Option<usize>,
}

impl OperatorCreditAssignment {
    /// Builds a credit key from selected-neighborhood feedback.
    #[must_use]
    pub fn from_feedback(feedback: &NeighborhoodFeedback) -> Self {
        Self::from_neighborhood(&feedback.neighborhood, feedback.candidate_count)
    }

    /// Builds a credit key from a selected neighborhood and evaluated-candidate
    /// count.
    #[must_use]
    pub fn from_neighborhood(neighborhood: &Neighborhood, candidate_count: usize) -> Self {
        let difficulty = neighborhood.difficulty_decision.as_ref();
        let selected_action = selected_action(neighborhood);
        Self {
            selector_id: credit_selector_id(neighborhood),
            destroy_family: destroy_family(neighborhood, selected_action),
            producer_sampler: producer_sampler(selected_action),
            size_bucket: Some(NeighborhoodSizeBucket::from_free_entity_count(
                neighborhood.free_entities.len(),
            )),
            destroy_severity: difficulty.map(|decision| decision.severity.severity),
            repair_mode: neighborhood.sampled_repair_mode(),
            repair_operator_id: selected_action.map(|action| action.repair_operator_id.clone()),
            repair_config_id: selected_action.map(|action| action.repair_config_id.clone()),
            repair_budget: neighborhood.sampled_repair_budget(),
            requested_scope_entity_count: Some(neighborhood.free_entities.len()),
            dirty_region_count: Some(neighborhood.dirty_regions.len()),
            requested_repair_candidate_count: neighborhood
                .sampled_repair_pool()
                .map(crate::RepairPoolOptions::max_candidate_count)
                .or_else(|| (candidate_count > 0).then_some(candidate_count)),
        }
    }

    /// Builds a credit key from one sampling record.
    #[must_use]
    pub fn from_sampling_record(
        selector_id: Option<SelectorId>,
        record: &NeighborhoodSamplingRecord,
    ) -> Self {
        let features = &record.ranking.features;
        let difficulty = features.difficulty_decision.as_ref();
        Self {
            selector_id,
            destroy_family: Some(features.destroy_family.clone()),
            producer_sampler: Some(features.producer_sampler.clone()),
            size_bucket: Some(features.size_bucket),
            destroy_severity: difficulty.map(|decision| decision.severity.severity),
            repair_mode: Some(features.repair_mode),
            repair_operator_id: None,
            repair_config_id: None,
            repair_budget: Some(features.repair_budget),
            requested_scope_entity_count: Some(features.free_entity_count),
            dirty_region_count: Some(features.dirty_region_count),
            requested_repair_candidate_count: Some(features.requested_repair_candidate_count),
        }
    }

    /// Builds a credit key for the selected sampled record, using the actual
    /// repair allocation that reached the backend after operator overrides.
    #[must_use]
    pub fn from_selected_sampling_record(
        selector_id: Option<SelectorId>,
        neighborhood: &Neighborhood,
        record: &NeighborhoodSamplingRecord,
        candidate_count: usize,
    ) -> Self {
        let mut credit = Self::from_sampling_record(selector_id, record);
        let selected_action = selected_action(neighborhood);
        if let Some(action) = selected_action {
            let fallback_selector_id = credit.selector_id.take();
            credit.selector_id = credit_selector_id(neighborhood).or(fallback_selector_id);
            credit.destroy_family = Some(action.destroy.family_id().clone());
            credit.producer_sampler =
                producer_sampler(Some(action)).or_else(|| credit.producer_sampler.clone());
            credit.repair_operator_id = Some(action.repair_operator_id.clone());
            credit.repair_config_id = Some(action.repair_config_id.clone());
        }
        credit.repair_mode = neighborhood.sampled_repair_mode();
        credit.repair_budget = neighborhood.sampled_repair_budget();
        credit.requested_repair_candidate_count = neighborhood
            .sampled_repair_pool()
            .map(crate::RepairPoolOptions::max_candidate_count)
            .or_else(|| (candidate_count > 0).then_some(candidate_count));
        credit
    }
}

fn selected_action(neighborhood: &Neighborhood) -> Option<&LnsOperatorAction> {
    neighborhood
        .operator_selection
        .as_ref()
        .map(OperatorSelectionEvidence::selected_action)
}

fn credit_selector_id(neighborhood: &Neighborhood) -> Option<SelectorId> {
    neighborhood
        .operator_selection
        .as_ref()
        .map(|evidence| evidence.selector_id.clone())
        .or_else(|| neighborhood.selector_id.clone())
}

fn destroy_family(
    neighborhood: &Neighborhood,
    selected_action: Option<&LnsOperatorAction>,
) -> Option<SelectorId> {
    selected_action
        .map(|action| action.destroy.family_id().clone())
        .or_else(|| neighborhood.selector_id.clone())
}

fn producer_sampler(selected_action: Option<&LnsOperatorAction>) -> Option<SelectorId> {
    let action = selected_action?;
    match &action.destroy {
        DestroyOperatorKind::SamplingFamily {
            producer_sampler, ..
        } => producer_sampler.clone(),
        DestroyOperatorKind::Selector { .. } | DestroyOperatorKind::Domain { .. } => None,
    }
}
