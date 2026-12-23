// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Checked deterministic work accounting for candidate-selection traversal.

use serde::{Deserialize, Serialize};

/// Exact deterministic work counters for one candidate-selection traversal.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    Serialize,
    Deserialize,
    bon::Builder,
)]
pub struct CandidateSelectionSearchWork {
    #[builder(default)]
    /// Branching search cycles: continuation polls charged to a candidate
    /// trial. Bounded independently of [`Self::propagation_cycles`], because a
    /// policy that propagates harder must not consume the budget that decides
    /// how far the search branches.
    pub branching_cycles: u64,
    #[builder(default)]
    /// Propagation search cycles: continuation polls charged to an inference
    /// step between two trials.
    pub propagation_cycles: u64,
    #[builder(default)]
    /// Branch decisions taken.
    pub decisions: u64,
    #[builder(default)]
    /// Candidate values tried.
    pub candidate_trials: u64,
    #[builder(default)]
    /// Singleton domains propagated to a fixpoint.
    pub singleton_propagations: u64,
    #[builder(default)]
    /// Effective conflict masks applied.
    pub conflict_mask_applications: u64,
    #[builder(default)]
    /// Directed arcs revised by maintaining arc consistency.
    pub arc_revisions: u64,
    #[builder(default)]
    /// 64-bit domain words examined while revising directed arcs.
    ///
    /// Renamed from `support_checks`, which counted candidate/support pairs.
    /// The support test is now a word-wise scan that short-circuits on the
    /// first word holding a live value outside the arc's forbidden set, so
    /// there is no per-candidate probe left to count. The rename is the point:
    /// under the old name a pair count and a word count are the same field
    /// with different meanings, and nothing downstream could tell them apart.
    pub support_words_examined: u64,
    #[builder(default)]
    /// Directed arcs inserted into the deduplicated propagation queue.
    pub arc_queue_insertions: u64,
    #[builder(default)]
    /// Candidate values removed from domains.
    pub removed_values: u64,
    #[builder(default)]
    /// Propagation steps that emptied a domain.
    pub empty_domain_prunes: u64,
    #[builder(default)]
    /// Complete assignments reached.
    pub completed_assignments: u64,
    #[builder(default)]
    /// Branch-mark restores.
    pub backtracks: u64,
    #[builder(default)]
    /// Maximum number of trail entries retained at once.
    pub maximum_trail_depth: u64,
    #[builder(default)]
    /// Maximum number of directed arcs retained in the propagation queue.
    pub maximum_queue_depth: u64,
    #[builder(default)]
    /// Entries compared after the bounded pool reached capacity.
    pub pool_comparisons: u64,
    #[builder(default)]
    /// Candidate evictions evaluated for equal-score coverage.
    pub pool_eviction_evaluations: u64,
    #[builder(default)]
    /// Equal-score entries admitted by assignment coverage.
    pub pool_coverage_replacements: u64,
    #[builder(default)]
    /// Assignment-pair Hamming evaluations performed by pool retention.
    pub pool_hamming_evaluations: u64,
    #[builder(default)]
    /// Choice coordinates compared in pool-retention Hamming evaluations.
    pub pool_hamming_coordinates: u64,
}

impl CandidateSelectionSearchWork {
    /// Records work in a named counter, failing on overflow.
    pub fn checked_add(
        &mut self,
        counter: CandidateSelectionSearchWorkCounter,
        amount: u64,
    ) -> Result<(), CandidateSelectionSearchWorkError> {
        let slot = match counter {
            CandidateSelectionSearchWorkCounter::BranchingCycles => &mut self.branching_cycles,
            CandidateSelectionSearchWorkCounter::PropagationCycles => &mut self.propagation_cycles,
            CandidateSelectionSearchWorkCounter::Decisions => &mut self.decisions,
            CandidateSelectionSearchWorkCounter::CandidateTrials => &mut self.candidate_trials,
            CandidateSelectionSearchWorkCounter::SingletonPropagations => {
                &mut self.singleton_propagations
            }
            CandidateSelectionSearchWorkCounter::ConflictMaskApplications => {
                &mut self.conflict_mask_applications
            }
            CandidateSelectionSearchWorkCounter::ArcRevisions => &mut self.arc_revisions,
            CandidateSelectionSearchWorkCounter::SupportWordsExamined => {
                &mut self.support_words_examined
            }
            CandidateSelectionSearchWorkCounter::ArcQueueInsertions => {
                &mut self.arc_queue_insertions
            }
            CandidateSelectionSearchWorkCounter::RemovedValues => &mut self.removed_values,
            CandidateSelectionSearchWorkCounter::EmptyDomainPrunes => &mut self.empty_domain_prunes,
            CandidateSelectionSearchWorkCounter::CompletedAssignments => {
                &mut self.completed_assignments
            }
            CandidateSelectionSearchWorkCounter::Backtracks => &mut self.backtracks,
        };
        *slot = slot
            .checked_add(amount)
            .ok_or(CandidateSelectionSearchWorkError {
                counter,
                current: *slot,
                increment: amount,
            })?;
        Ok(())
    }

    /// Observes a trail depth without treating the maximum as additive work.
    pub fn observe_maximum_trail_depth(&mut self, depth: u64) {
        self.maximum_trail_depth = self.maximum_trail_depth.max(depth);
    }

    /// Observes a queue high-water mark without treating it as additive work.
    pub fn observe_maximum_queue_depth(&mut self, depth: u64) {
        self.maximum_queue_depth = self.maximum_queue_depth.max(depth);
    }
}

/// Counter families accepted by [`CandidateSelectionSearchWork::checked_add`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum CandidateSelectionSearchWorkCounter {
    /// Branching search cycles.
    BranchingCycles,
    /// Propagation search cycles.
    PropagationCycles,
    /// Branch decisions.
    Decisions,
    /// Candidate trials.
    CandidateTrials,
    /// Singleton propagations.
    SingletonPropagations,
    /// Effective mask applications.
    ConflictMaskApplications,
    /// Directed arc revisions.
    ArcRevisions,
    /// 64-bit domain words examined by an arc's support scan.
    ///
    /// Renamed from `SupportChecks`, which counted candidate/support pairs;
    /// values recorded under the old name are not comparable.
    SupportWordsExamined,
    /// Directed arc queue insertions.
    ArcQueueInsertions,
    /// Removed values.
    RemovedValues,
    /// Empty-domain prunes.
    EmptyDomainPrunes,
    /// Complete assignments.
    CompletedAssignments,
    /// Backtracks.
    Backtracks,
}

/// Overflow while recording deterministic candidate-selection search work.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, thiserror::Error)]
#[error(
    "candidate-selection search-work counter {counter:?} overflowed at {current} + {increment}"
)]
pub struct CandidateSelectionSearchWorkError {
    /// Counter that overflowed.
    pub counter: CandidateSelectionSearchWorkCounter,
    /// Counter value before the attempted increment.
    pub current: u64,
    /// Attempted increment.
    pub increment: u64,
}
