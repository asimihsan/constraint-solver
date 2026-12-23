// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Sampling allocation and decision records.

use serde::{Deserialize, Serialize};

use crate::{CpSolveBudget, NeighborhoodSampleId, RepairMode, RepairPoolOptions};

use super::model::{
    NeighborhoodCandidate, NeighborhoodCandidateFeatures, NeighborhoodFeatureBatch,
    RankedNeighborhoodCandidate,
};

/// Repair budget allocated to a selected sampled neighborhood.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AllocatedRepairBudget {
    /// Repair mode requested for this selected neighborhood.
    pub repair_mode: RepairMode,
    /// Backend repair budget requested for this selected neighborhood.
    pub repair_budget: CpSolveBudget,
    /// Repair-candidate pool requested for this selected neighborhood.
    pub repair_pool: RepairPoolOptions,
}

impl AllocatedRepairBudget {
    /// Creates an allocation.
    #[must_use]
    pub const fn new(
        repair_mode: RepairMode,
        repair_budget: CpSolveBudget,
        repair_pool: RepairPoolOptions,
    ) -> Self {
        Self {
            repair_mode,
            repair_budget,
            repair_pool,
        }
    }

    /// Requested repair-candidate pool count.
    #[must_use]
    pub const fn requested_candidate_count(&self) -> usize {
        self.repair_pool.max_candidate_count()
    }
}

/// One selected neighborhood in the allocation queue.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SelectedRepairNeighborhood {
    /// Stable sampled-neighborhood ID.
    pub sample_id: NeighborhoodSampleId,
    /// Allocation attached to the selected repair.
    pub allocation: AllocatedRepairBudget,
}

/// Selected repair queue produced by the allocator.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SelectedRepairQueue {
    /// Selected neighborhoods in repair order.
    pub selections: Vec<SelectedRepairNeighborhood>,
}

impl SelectedRepairQueue {
    /// Returns the first selected repair, matching current one-neighborhood LNS.
    #[must_use]
    pub fn first(&self) -> Option<&SelectedRepairNeighborhood> {
        self.selections.first()
    }
}

/// Deterministic repair-budget allocator for ranked neighborhoods.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairBudgetAllocator;

impl RepairBudgetAllocator {
    /// Current robust default: repair one sampled neighborhood per LNS iteration.
    #[must_use]
    pub const fn one_selected() -> Self {
        Self
    }

    /// Selects a repair queue from ranked neighborhoods.
    #[must_use]
    pub fn select_queue(
        &self,
        ranked: &[RankedNeighborhoodCandidate],
        candidates: &[&NeighborhoodCandidate],
    ) -> SelectedRepairQueue {
        let selections = ranked
            .iter()
            .take(1)
            .filter_map(|ranked_candidate| {
                candidates
                    .get(ranked_candidate.candidate_index)
                    .map(|candidate| SelectedRepairNeighborhood {
                        sample_id: candidate.sample_id.clone(),
                        allocation: AllocatedRepairBudget::new(
                            candidate.repair_mode,
                            candidate.repair_budget,
                            candidate.repair_pool,
                        ),
                    })
            })
            .collect();
        SelectedRepairQueue { selections }
    }
}

/// Why one sampled neighborhood was not selected for repair.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NeighborhoodSamplingRejectionReason {
    /// A stronger ranked sample was selected.
    LowerRank,
    /// No repair budget was allocated to this sample.
    NoAllocatedBudget,
}

impl NeighborhoodSamplingRejectionReason {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::LowerRank => "lower-rank",
            Self::NoAllocatedBudget => "no-allocated-budget",
        }
    }
}

/// Full ranking record for one sampled neighborhood.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodRankingRecord {
    /// Candidate features consumed by the ranker.
    pub features: NeighborhoodCandidateFeatures,
    /// Ranking outcome.
    pub ranking: RankedNeighborhoodCandidate,
}

/// Selected/rejected record for one sampled neighborhood.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodSamplingRecord {
    /// Candidate features and ranking outcome.
    pub ranking: NeighborhoodRankingRecord,
    /// Whether this sample was selected for repair.
    pub selected: bool,
    /// Allocation for selected samples.
    pub allocation: Option<AllocatedRepairBudget>,
    /// Rejection reason for non-selected samples.
    pub rejection_reason: Option<NeighborhoodSamplingRejectionReason>,
}

/// Sampling decision attached to the selected neighborhood and LNS reports.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodSamplingDecision {
    /// Selected sample ID.
    pub selected_sample_id: NeighborhoodSampleId,
    /// Number of sampled neighborhoods.
    pub sampled_count: usize,
    /// Number of selected neighborhoods.
    pub selected_count: usize,
    /// Number of sampled neighborhoods not selected.
    pub rejected_count: usize,
    /// Ranking and allocation records for selected and rejected samples.
    pub records: Vec<NeighborhoodSamplingRecord>,
}

/// Slim projection of a sampling decision for trace/log rows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodSamplingSummary {
    /// Selected sample ID.
    pub selected_sample_id: NeighborhoodSampleId,
    /// Number of sampled neighborhoods.
    pub sampled_count: usize,
    /// Number of selected neighborhoods.
    pub selected_count: usize,
    /// Number of sampled neighborhoods not selected.
    pub rejected_count: usize,
    /// Ranker score for the selected sample.
    pub selected_rank_score: Option<i64>,
    /// Requested repair-candidate count for the selected sample.
    pub requested_repair_candidate_count: Option<usize>,
}

impl NeighborhoodSamplingDecision {
    /// Builds a sampling decision from features, ranking, and allocation.
    #[must_use]
    pub fn new(
        features: &NeighborhoodFeatureBatch,
        ranked: Vec<RankedNeighborhoodCandidate>,
        queue: &SelectedRepairQueue,
    ) -> Option<Self> {
        let selected = queue.first()?;
        let records = ranked
            .into_iter()
            .filter_map(|ranking| {
                features
                    .candidates
                    .get(ranking.candidate_index)
                    .map(|feature| sampling_record(feature, ranking, queue))
            })
            .collect::<Vec<_>>();
        let selected_count = records.iter().filter(|record| record.selected).count();
        Some(Self {
            selected_sample_id: selected.sample_id.clone(),
            sampled_count: records.len(),
            selected_count,
            rejected_count: records.len().saturating_sub(selected_count),
            records,
        })
    }

    /// Returns the selected repair allocation.
    #[must_use]
    pub fn selected_allocation(&self) -> Option<&AllocatedRepairBudget> {
        self.records
            .iter()
            .find(|record| record.selected)
            .and_then(|record| record.allocation.as_ref())
    }

    /// Returns the selected ranking record.
    #[must_use]
    pub fn selected_record(&self) -> Option<&NeighborhoodSamplingRecord> {
        self.records.iter().find(|record| record.selected)
    }

    /// Returns a compact scalar summary for observability rows.
    #[must_use]
    pub fn summary(&self) -> NeighborhoodSamplingSummary {
        let selected = self.selected_record();
        NeighborhoodSamplingSummary {
            selected_sample_id: self.selected_sample_id.clone(),
            sampled_count: self.sampled_count,
            selected_count: self.selected_count,
            rejected_count: self.rejected_count,
            selected_rank_score: selected.map(|record| record.ranking.ranking.score),
            requested_repair_candidate_count: self
                .selected_allocation()
                .map(AllocatedRepairBudget::requested_candidate_count),
        }
    }
}

fn sampling_record(
    feature: &NeighborhoodCandidateFeatures,
    ranking: RankedNeighborhoodCandidate,
    queue: &SelectedRepairQueue,
) -> NeighborhoodSamplingRecord {
    let allocation = queue
        .selections
        .iter()
        .find(|selection| selection.sample_id == ranking.sample_id)
        .map(|selection| selection.allocation.clone());
    let selected = allocation.is_some();
    NeighborhoodSamplingRecord {
        ranking: NeighborhoodRankingRecord {
            features: feature.clone(),
            ranking,
        },
        selected,
        allocation,
        rejection_reason: (!selected).then_some(NeighborhoodSamplingRejectionReason::LowerRank),
    }
}
