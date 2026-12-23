// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pre-repair neighborhood sampling, ranking, and budget allocation.

#[path = "sampling/decision.rs"]
mod decision;
#[path = "sampling/model.rs"]
mod model;
#[path = "sampling/selector.rs"]
mod selector;

pub use decision::{
    AllocatedRepairBudget, NeighborhoodRankingRecord, NeighborhoodSamplingDecision,
    NeighborhoodSamplingRecord, NeighborhoodSamplingRejectionReason, NeighborhoodSamplingSummary,
    RepairBudgetAllocator, SelectedRepairNeighborhood, SelectedRepairQueue,
};
pub use model::{
    NeighborhoodCandidate, NeighborhoodCandidateFeatures, NeighborhoodFeatureBatch,
    NeighborhoodRankingReason, NeighborhoodSizeBucket, RankedNeighborhoodCandidate,
    RecentNeighborhoodOutcomes,
};
pub use selector::{
    DeterministicNeighborhoodRanker, NeighborhoodRanker, NeighborhoodSampler,
    SamplingNeighborhoodSelector,
};
