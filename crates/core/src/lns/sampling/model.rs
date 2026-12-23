// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed sampling records shared by rankers, selectors, and reports.

use serde::{Deserialize, Serialize};

use crate::{
    CpSolveBudget, NeighborhoodSampleId, RepairMode, RepairPoolOptions, SelectorId, SourceLabel,
};

use super::super::{
    Neighborhood, NeighborhoodDifficultyDecision, NeighborhoodFeedback, NeighborhoodOutcomeKind,
};

/// Coarse generic size bucket for a sampled neighborhood.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NeighborhoodSizeBucket {
    /// One mutable entity.
    Single,
    /// Two to four mutable entities.
    Small,
    /// Five to twelve mutable entities.
    Medium,
    /// More than twelve mutable entities.
    Large,
}

impl NeighborhoodSizeBucket {
    /// Derives the default bucket from the free-entity count.
    #[must_use]
    pub const fn from_free_entity_count(count: usize) -> Self {
        match count {
            0 | 1 => Self::Single,
            2..=4 => Self::Small,
            5..=12 => Self::Medium,
            _ => Self::Large,
        }
    }

    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }
}

/// Recent outcome counters for one destroy/repair family.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecentNeighborhoodOutcomes {
    /// Number of times the family was selected.
    pub selected_count: u64,
    /// Attempts that produced a domain-evaluable repair candidate.
    pub repaired_candidate_count: u64,
    /// Attempts that improved the current state.
    pub improving_count: u64,
    /// Attempts rejected after candidate evaluation.
    pub rejected_count: u64,
    /// Attempts that timed out, failed to build, or were unsupported.
    pub no_candidate_count: u64,
    /// Failed attempts with selector-usable failure evidence.
    pub failure_signal_count: u64,
}

impl RecentNeighborhoodOutcomes {
    /// Records one selector feedback event.
    pub fn record(&mut self, feedback: &NeighborhoodFeedback) {
        self.selected_count = self.selected_count.saturating_add(1);
        if feedback.outcome.produced_repair_candidate() {
            self.repaired_candidate_count = self.repaired_candidate_count.saturating_add(1);
        }
        if feedback.outcome.improves_current_score() {
            self.improving_count = self.improving_count.saturating_add(1);
        }
        if matches!(
            feedback.outcome,
            NeighborhoodOutcomeKind::Rejected | NeighborhoodOutcomeKind::RejectedByMemory
        ) {
            self.rejected_count = self.rejected_count.saturating_add(1);
        }
        if feedback.outcome.timeout_or_no_candidate() {
            self.no_candidate_count = self.no_candidate_count.saturating_add(1);
        }
        if feedback.infeasible_core_is_explained() {
            self.failure_signal_count = self.failure_signal_count.saturating_add(1);
        }
    }
}

/// Generic feature record for one sampled neighborhood candidate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodCandidateFeatures {
    /// Stable sampled-neighborhood ID.
    pub sample_id: NeighborhoodSampleId,
    /// Neighborhood name.
    pub neighborhood: String,
    /// Destroy/operator family that generated the sample.
    pub destroy_family: SelectorId,
    /// Sampler that produced this candidate for feedback routing.
    pub producer_sampler: SelectorId,
    /// Repair mode requested if this sample is selected.
    pub repair_mode: RepairMode,
    /// Backend repair budget estimate/allocation request.
    pub repair_budget: CpSolveBudget,
    /// Requested repair-candidate pool count.
    pub requested_repair_candidate_count: usize,
    /// Coarse generic size bucket.
    pub size_bucket: NeighborhoodSizeBucket,
    /// Entities repair may mutate.
    pub free_entity_count: usize,
    /// Entities frozen outside this sample.
    pub frozen_entity_count: usize,
    /// Dirty regions attached to this sample.
    pub dirty_region_count: usize,
    /// Source labels attached to this sample.
    pub source_label_count: usize,
    /// Domain source labels promoted to ranking features.
    pub source_labels: Vec<SourceLabel>,
    /// Typed relationship evidence count supplied by the domain or graph analysis.
    pub relationship_edge_count: usize,
    /// Selector-usable failure hints related to this sample.
    pub failure_hint_count: usize,
    /// Recent outcome counters for this sample's destroy family.
    pub recent_outcomes: RecentNeighborhoodOutcomes,
    /// Difficulty decision used to shape this sample, if any.
    pub difficulty_decision: Option<NeighborhoodDifficultyDecision>,
}

impl NeighborhoodCandidateFeatures {
    /// Builds generic features from a candidate and recent family outcomes.
    #[must_use]
    pub fn from_candidate(
        candidate: &NeighborhoodCandidate,
        producer_sampler: &SelectorId,
        recent_outcomes: RecentNeighborhoodOutcomes,
    ) -> Self {
        let neighborhood = &candidate.neighborhood;
        Self {
            sample_id: candidate.sample_id.clone(),
            neighborhood: neighborhood.name.clone(),
            destroy_family: candidate.destroy_family.clone(),
            producer_sampler: producer_sampler.clone(),
            repair_mode: candidate.repair_mode,
            repair_budget: candidate.repair_budget,
            requested_repair_candidate_count: candidate.repair_pool.max_candidate_count(),
            size_bucket: candidate.size_bucket,
            free_entity_count: neighborhood.free_entities.len(),
            frozen_entity_count: neighborhood.frozen_entities.len(),
            dirty_region_count: neighborhood.dirty_regions.len(),
            source_label_count: neighborhood.source_labels.len(),
            source_labels: neighborhood.source_labels.clone(),
            relationship_edge_count: candidate.relationship_edge_count,
            failure_hint_count: candidate.failure_hint_count,
            recent_outcomes,
            difficulty_decision: neighborhood.difficulty_decision.clone(),
        }
    }
}

/// One sampled neighborhood before ranking.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodCandidate {
    /// Stable sampled-neighborhood ID.
    pub sample_id: NeighborhoodSampleId,
    /// Destroy/operator family that generated this candidate.
    pub destroy_family: SelectorId,
    /// Bounded repair scope to run if selected.
    pub neighborhood: Neighborhood,
    /// Repair mode requested for the selected subproblem.
    pub repair_mode: RepairMode,
    /// Backend repair budget requested for the selected subproblem.
    pub repair_budget: CpSolveBudget,
    /// Repair-candidate pool requested for the selected subproblem.
    pub repair_pool: RepairPoolOptions,
    /// Coarse size bucket used by deterministic rankers and later selectors.
    pub size_bucket: NeighborhoodSizeBucket,
    /// Generic relationship edge count or summary score for the sample.
    pub relationship_edge_count: usize,
    /// Selector-usable failure hints related to the sample.
    pub failure_hint_count: usize,
}

impl NeighborhoodCandidate {
    /// Creates a sampled neighborhood with default repair configuration.
    #[must_use]
    pub fn new(
        sample_id: impl Into<NeighborhoodSampleId>,
        destroy_family: impl Into<SelectorId>,
        neighborhood: Neighborhood,
    ) -> Self {
        let size_bucket =
            NeighborhoodSizeBucket::from_free_entity_count(neighborhood.free_entities.len());
        Self {
            sample_id: sample_id.into(),
            destroy_family: destroy_family.into(),
            neighborhood,
            repair_mode: RepairMode::Feasibility,
            repair_budget: CpSolveBudget::unbounded(),
            repair_pool: RepairPoolOptions::default(),
            size_bucket,
            relationship_edge_count: 0,
            failure_hint_count: 0,
        }
    }

    /// Sets the requested repair mode.
    #[must_use]
    pub const fn with_repair_mode(mut self, repair_mode: RepairMode) -> Self {
        self.repair_mode = repair_mode;
        self
    }

    /// Sets the requested repair budget.
    #[must_use]
    pub const fn with_repair_budget(mut self, repair_budget: CpSolveBudget) -> Self {
        self.repair_budget = repair_budget;
        self
    }

    /// Sets the requested repair-candidate pool.
    #[must_use]
    pub const fn with_repair_pool(mut self, repair_pool: RepairPoolOptions) -> Self {
        self.repair_pool = repair_pool;
        self
    }

    /// Overrides the default size bucket.
    #[must_use]
    pub const fn with_size_bucket(mut self, size_bucket: NeighborhoodSizeBucket) -> Self {
        self.size_bucket = size_bucket;
        self
    }

    /// Sets relationship edge evidence for ranking.
    #[must_use]
    pub const fn with_relationship_edge_count(mut self, relationship_edge_count: usize) -> Self {
        self.relationship_edge_count = relationship_edge_count;
        self
    }

    /// Sets selector-usable failure hint count for ranking.
    #[must_use]
    pub const fn with_failure_hint_count(mut self, failure_hint_count: usize) -> Self {
        self.failure_hint_count = failure_hint_count;
        self
    }
}

/// Feature batch consumed by deterministic rankers and future advisors.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodFeatureBatch {
    /// Candidate feature rows in deterministic sample order.
    pub candidates: Vec<NeighborhoodCandidateFeatures>,
}

impl NeighborhoodFeatureBatch {
    /// Builds a feature batch from sampled candidates and recent outcomes.
    #[must_use]
    pub const fn new(candidates: Vec<NeighborhoodCandidateFeatures>) -> Self {
        Self { candidates }
    }
}

/// Typed reason a deterministic ranker preferred or penalized a sample.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NeighborhoodRankingReason {
    /// Candidate has selector-usable failure hints.
    FailureHints,
    /// Candidate carries relationship evidence.
    RelationshipEvidence,
    /// Difficulty policy asked to grow.
    DifficultyGrowth,
    /// Candidate has recent improvements.
    RecentImprovement,
    /// Candidate recently timed out or produced no repair candidate.
    RecentNoCandidate,
    /// Candidate requests a larger repair pool.
    CandidatePoolDiversity,
    /// Stable ID tie-break kept ordering deterministic.
    StableTieBreak,
}

impl NeighborhoodRankingReason {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::FailureHints => "failure-hints",
            Self::RelationshipEvidence => "relationship-evidence",
            Self::DifficultyGrowth => "difficulty-growth",
            Self::RecentImprovement => "recent-improvement",
            Self::RecentNoCandidate => "recent-no-candidate",
            Self::CandidatePoolDiversity => "candidate-pool-diversity",
            Self::StableTieBreak => "stable-tie-break",
        }
    }
}

/// Ranking result for one sampled neighborhood.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RankedNeighborhoodCandidate {
    /// Stable sampled-neighborhood ID.
    pub sample_id: NeighborhoodSampleId,
    /// Original index inside the feature batch.
    pub candidate_index: usize,
    /// Deterministic score; larger is better.
    pub score: i64,
    /// Zero-based rank after sorting; lower is better.
    pub rank: usize,
    /// Typed ranking reasons.
    pub reasons: Vec<NeighborhoodRankingReason>,
}
