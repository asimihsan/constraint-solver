// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Selector wrapper that samples and ranks neighborhoods before repair.

use std::collections::BTreeMap;

use crate::SelectorId;

use super::{
    NeighborhoodCandidate, NeighborhoodFeatureBatch, NeighborhoodRankingReason,
    RankedNeighborhoodCandidate, RecentNeighborhoodOutcomes, RepairBudgetAllocator,
};

use super::super::{DifficultyDirection, Neighborhood, NeighborhoodFeedback, NeighborhoodSelector};

/// Produces candidate neighborhoods for one LNS iteration.
pub trait NeighborhoodSampler<P: ?Sized> {
    /// Stable sampler/operator family ID.
    fn sampler_id(&self) -> &str;

    /// Samples bounded candidate neighborhoods.
    fn sample(&mut self, problem: &P, iteration: u64, seed: u64) -> Vec<NeighborhoodCandidate>;

    /// Receives feedback for selected neighborhoods from this sampler family.
    fn feedback(&mut self, _feedback: &NeighborhoodFeedback) {}
}

/// Ranks sampled neighborhoods from generic feature batches.
pub trait NeighborhoodRanker {
    /// Returns deterministic ranked candidates. Lower `rank` is better.
    fn rank(&self, features: &NeighborhoodFeatureBatch) -> Vec<RankedNeighborhoodCandidate>;
}

/// First deterministic hand-coded ranker for sampled neighborhoods.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeterministicNeighborhoodRanker;

impl NeighborhoodRanker for DeterministicNeighborhoodRanker {
    fn rank(&self, features: &NeighborhoodFeatureBatch) -> Vec<RankedNeighborhoodCandidate> {
        let mut ranked = features
            .candidates
            .iter()
            .enumerate()
            .map(|(candidate_index, candidate_features)| {
                let (score, reasons) = score_features(candidate_features);
                RankedNeighborhoodCandidate {
                    sample_id: candidate_features.sample_id.clone(),
                    candidate_index,
                    score,
                    rank: 0,
                    reasons,
                }
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.sample_id.cmp(&right.sample_id))
        });
        mark_stable_ties(&mut ranked);
        for (rank, candidate) in ranked.iter_mut().enumerate() {
            candidate.rank = rank;
        }
        ranked
    }
}

fn mark_stable_ties(ranked: &mut [RankedNeighborhoodCandidate]) {
    let mut start = 0;
    while start < ranked.len() {
        let score = ranked[start].score;
        let end = ranked[start..]
            .iter()
            .position(|candidate| candidate.score != score)
            .map_or(ranked.len(), |offset| start + offset);
        if end.saturating_sub(start) > 1 {
            for candidate in &mut ranked[start..end] {
                candidate
                    .reasons
                    .push(NeighborhoodRankingReason::StableTieBreak);
            }
        }
        start = end;
    }
}

fn score_features(
    features: &super::NeighborhoodCandidateFeatures,
) -> (i64, Vec<NeighborhoodRankingReason>) {
    let mut score = 0_i64;
    let mut reasons = Vec::new();
    if features.failure_hint_count > 0 || features.recent_outcomes.failure_signal_count > 0 {
        score = score.saturating_add(100);
        reasons.push(NeighborhoodRankingReason::FailureHints);
    }
    if features.relationship_edge_count > 0 {
        score = score.saturating_add(
            i64::try_from(features.relationship_edge_count)
                .unwrap_or(i64::MAX)
                .saturating_mul(5),
        );
        reasons.push(NeighborhoodRankingReason::RelationshipEvidence);
    }
    if features
        .difficulty_decision
        .as_ref()
        .is_some_and(|decision| decision.size.direction == DifficultyDirection::Increase)
    {
        score = score.saturating_add(40);
        reasons.push(NeighborhoodRankingReason::DifficultyGrowth);
    }
    if features.recent_outcomes.improving_count > 0 {
        score = score.saturating_add(10);
        reasons.push(NeighborhoodRankingReason::RecentImprovement);
    }
    if features.recent_outcomes.no_candidate_count > 0 {
        score = score.saturating_sub(20);
        reasons.push(NeighborhoodRankingReason::RecentNoCandidate);
    }
    if features.requested_repair_candidate_count > 1 {
        score = score.saturating_add(5);
        reasons.push(NeighborhoodRankingReason::CandidatePoolDiversity);
    }
    (score, reasons)
}

struct SamplerSlot<P> {
    id: SelectorId,
    sampler: Box<dyn NeighborhoodSampler<P>>,
}

struct SampledCandidate {
    producer_sampler: SelectorId,
    candidate: NeighborhoodCandidate,
}

/// Neighborhood selector that ranks multiple sampled neighborhoods per iteration.
pub struct SamplingNeighborhoodSelector<P, R = DeterministicNeighborhoodRanker> {
    id: SelectorId,
    samplers: Vec<SamplerSlot<P>>,
    ranker: R,
    allocator: RepairBudgetAllocator,
    recent_outcomes: BTreeMap<SelectorId, RecentNeighborhoodOutcomes>,
}

impl<P> SamplingNeighborhoodSelector<P, DeterministicNeighborhoodRanker> {
    /// Creates a selector using the default deterministic ranker.
    #[must_use]
    pub fn deterministic(id: impl Into<SelectorId>) -> Self {
        Self::new(
            id,
            DeterministicNeighborhoodRanker,
            RepairBudgetAllocator::one_selected(),
        )
    }
}

impl<P, R> SamplingNeighborhoodSelector<P, R> {
    /// Creates a sampling selector with explicit ranker and allocator.
    #[must_use]
    pub fn new(id: impl Into<SelectorId>, ranker: R, allocator: RepairBudgetAllocator) -> Self {
        Self {
            id: id.into(),
            samplers: Vec::new(),
            ranker,
            allocator,
            recent_outcomes: BTreeMap::new(),
        }
    }

    /// Adds one sampler/operator family.
    #[must_use]
    pub fn with_sampler<S>(mut self, sampler: S) -> Self
    where
        S: NeighborhoodSampler<P> + 'static,
    {
        let id = SelectorId::from(sampler.sampler_id());
        assert!(
            !id.as_str().is_empty(),
            "neighborhood sampler ID must not be empty"
        );
        assert!(
            !self.samplers.iter().any(|slot| slot.id == id),
            "duplicate neighborhood sampler ID: {id}"
        );
        self.samplers.push(SamplerSlot {
            id,
            sampler: Box::new(sampler),
        });
        self
    }

    fn sample_candidates(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
    ) -> Vec<SampledCandidate> {
        self.samplers
            .iter_mut()
            .flat_map(|slot| {
                let producer_sampler = slot.id.clone();
                slot.sampler
                    .sample(problem, iteration, seed)
                    .into_iter()
                    .map(move |candidate| SampledCandidate {
                        producer_sampler: producer_sampler.clone(),
                        candidate,
                    })
            })
            .collect()
    }

    fn feature_batch(&self, candidates: &[SampledCandidate]) -> NeighborhoodFeatureBatch {
        NeighborhoodFeatureBatch::new(
            candidates
                .iter()
                .map(|sample| {
                    let recent = self
                        .recent_outcomes
                        .get(&sample.candidate.destroy_family)
                        .copied()
                        .unwrap_or_default();
                    super::NeighborhoodCandidateFeatures::from_candidate(
                        &sample.candidate,
                        &sample.producer_sampler,
                        recent,
                    )
                })
                .collect(),
        )
    }
}

impl<P, R> NeighborhoodSelector<P> for SamplingNeighborhoodSelector<P, R>
where
    R: NeighborhoodRanker,
{
    fn selector_id(&self) -> &str {
        self.id.as_str()
    }

    fn select(&mut self, problem: &P, iteration: u64, seed: u64) -> Option<Neighborhood> {
        let mut samples = self.sample_candidates(problem, iteration, seed);
        if samples.is_empty() {
            return None;
        }
        let features = self.feature_batch(&samples);
        let ranked = self.ranker.rank(&features);
        let candidates = samples
            .iter()
            .map(|sample| &sample.candidate)
            .collect::<Vec<_>>();
        let queue = self.allocator.select_queue(&ranked, &candidates);
        let decision = super::NeighborhoodSamplingDecision::new(&features, ranked, &queue)?;
        let selected_index = decision.selected_record()?.ranking.ranking.candidate_index;
        if selected_index >= samples.len() {
            return None;
        }
        let mut neighborhood = samples.swap_remove(selected_index).candidate.neighborhood;
        neighborhood.selector_id = Some(self.id.clone());
        Some(neighborhood.with_sampling_decision(decision))
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        let Some(decision) = feedback.neighborhood.sampling_decision.as_ref() else {
            return;
        };
        let Some(selected) = decision.selected_record() else {
            return;
        };
        let family = selected.ranking.features.destroy_family.clone();
        let producer_sampler = selected.ranking.features.producer_sampler.clone();
        self.recent_outcomes
            .entry(family)
            .or_default()
            .record(feedback);
        if let Some(slot) = self
            .samplers
            .iter_mut()
            .find(|slot| slot.id == producer_sampler)
        {
            slot.sampler.feedback(feedback);
        }
    }
}
