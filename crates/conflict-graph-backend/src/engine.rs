// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical iterative depth-first propagation search.

#![allow(
    clippy::redundant_pub_crate,
    reason = "engine types are crate-internal but shared with the report mapper"
)]

#[path = "engine/search.rs"]
mod search;
#[cfg(feature = "search-study")]
pub use search::{branching_study, rank_bound_study};

use std::num::NonZeroUsize;

#[cfg(test)]
use constraint_solver_model::candidate_selection::backend_index::CandidateKey;
use constraint_solver_model::{
    CandidateSelectionContradictionRetention, CandidateSelectionOutcomeProjectionCause,
    CandidateSelectionSearchWork, CandidateSelectionSearchWorkCounter,
    CandidateSelectionSearchWorkError, CandidateSelectionValidationCause, CpSolveBudget,
    ExhaustedSearchCycleLimit, SearchCycleKind, SearchCycleLimits,
};

use self::search::RankedSelection;
use crate::learning::{DenseLearnedNogoodStatistics, LearnedNogoodPolicy};
use crate::preparation::PreparedConflictGraph;
use crate::state::{DenseContradiction, RestorationFailure};
#[cfg(feature = "search-study")]
pub(crate) use search::ComponentCursor;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SearchFailure {
    // The search-cycle counters are ordinary work counters now, so their
    // overflow is `CounterOverflow` like every other counter's. The separate
    // `SearchCycleOverflow` variant existed only because the meter kept its own
    // count, and a second overflow path for the same arithmetic is a second
    // place to get it wrong.
    CounterOverflow(CandidateSelectionSearchWorkError),
    InvariantViolation(SearchInvariant),
    ScoreValidation(CandidateSelectionValidationCause),
    OutcomeProjection(CandidateSelectionOutcomeProjectionCause),
    PoolRetention(constraint_solver_model::PoolRetentionError),
    RestorationFailure(RestorationFailure),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SearchInvariant {
    Preparation(crate::preparation::PrepareInvariant),
    MissingSingleton { item: usize },
    MissingCandidate { item: usize, ordinal: usize },
    MissingNeighborMask { item: usize, ordinal: usize },
    MissingArc { arc: usize },
    EmptyDomain { item: usize },
}

/// Closed terminal vocabulary for the complete one-subsolve traversal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SearchTerminal {
    Exhausted,
    GoalSatisfied,
    MoreSolutionsExist,
    BudgetExhausted(BudgetStop),
    Failed(SearchFailure),
}

/// Which budget stopped a truncated run.
///
/// Carried from the engine to the report rather than re-derived there from the
/// budget family: with two search-cycle limits the report would have to guess,
/// and which limit ran out is precisely what a `Truncated` status is asked to
/// explain.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BudgetStop {
    /// The complete-assignment limit.
    Assignments(std::num::NonZeroU64),
    /// One of the search-cycle limits.
    SearchCycles(ExhaustedSearchCycleLimit),
}

#[derive(Debug)]
pub(crate) struct SearchOutcome {
    terminal: SearchTerminal,
    solutions: Vec<RankedSelection>,
    observed_solutions: usize,
    work: CandidateSelectionSearchWork,
    retained_contradiction: RetainedDenseContradiction,
    learned: DenseLearnedNogoodStatistics,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RetainedDenseContradiction {
    /// One sealed chain, together with the rule that selected it.
    ///
    /// The rule is carried here rather than handed separately to the report,
    /// because a projection that takes both can be given a chain selected under
    /// one rule and a label naming another — structurally valid evidence that
    /// is false. Coupling them means the label cannot be wrong.
    Replayable {
        retention: CandidateSelectionContradictionRetention,
        chain: DenseContradiction,
    },
    Absent,
}

impl RetainedDenseContradiction {
    /// How many transitions the held chain has, if one is held.
    const fn transition_count(&self) -> Option<usize> {
        match self {
            Self::Replayable { chain, .. } => Some(chain.remaining_transitions.len() + 1),
            Self::Absent => None,
        }
    }
}

/// The contradiction-retention rule, stated once.
///
/// Both seal sites in `engine/search/propagation.rs` used to carry the same
/// bare condition — `if matches!(self.retained_contradiction, Absent)` — which
/// is "keep the first" written twice and named nowhere. Two sites agreeing by
/// discipline is the defect that keeps recurring here, so the rule is a value
/// and the sites ask it.
///
/// The question is asked **before** sealing, and takes the candidate's length
/// rather than the candidate, so the default policy still never seals a chain
/// it is going to discard.
pub(crate) trait ContradictionRetention {
    /// Whether a contradiction of `candidate_transitions` transitions should
    /// replace what is currently held.
    fn admits(self, held: &RetainedDenseContradiction, candidate_transitions: usize) -> bool;
}

impl ContradictionRetention for CandidateSelectionContradictionRetention {
    fn admits(self, held: &RetainedDenseContradiction, candidate_transitions: usize) -> bool {
        let Some(held_transitions) = held.transition_count() else {
            // Nothing is held: every policy keeps the first contradiction it
            // sees, and they differ only in what they do afterwards.
            return true;
        };
        match self {
            Self::FirstObserved => false,
            Self::LastObserved => true,
            Self::ShortestChain => candidate_transitions < held_transitions,
        }
    }
}

impl SearchOutcome {
    pub(crate) fn exhausted(work: CandidateSelectionSearchWork) -> Self {
        Self {
            terminal: SearchTerminal::Exhausted,
            solutions: Vec::new(),
            observed_solutions: 0,
            work,
            retained_contradiction: RetainedDenseContradiction::Absent,
            learned: DenseLearnedNogoodStatistics::default(),
        }
    }

    pub(crate) const fn from_parts(
        terminal: SearchTerminal,
        solutions: Vec<RankedSelection>,
        observed_solutions: usize,
        work: CandidateSelectionSearchWork,
        retained_contradiction: RetainedDenseContradiction,
        learned: DenseLearnedNogoodStatistics,
    ) -> Self {
        Self {
            terminal,
            solutions,
            observed_solutions,
            work,
            retained_contradiction,
            learned,
        }
    }

    /// Removes the conflict-analysis counters before the report consumes the
    /// rest of the outcome. Callers that do not ask for them drop them.
    pub(crate) fn take_learned_statistics(&mut self) -> DenseLearnedNogoodStatistics {
        std::mem::take(&mut self.learned)
    }

    pub(crate) fn into_parts(
        self,
    ) -> (
        SearchTerminal,
        Vec<RankedSelection>,
        usize,
        CandidateSelectionSearchWork,
        RetainedDenseContradiction,
    ) {
        (
            self.terminal,
            self.solutions,
            self.observed_solutions,
            self.work,
            self.retained_contradiction,
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Propagation {
    Feasible,
    Infeasible,
    Stop(SearchTerminal),
}

/// Reads a budget against the traversal's own published counters.
///
/// Deliberately holds no counters of its own. The cycle counts live in
/// [`CandidateSelectionSearchWork`], which is what the report publishes; a
/// second copy inside the meter would be two facts that have to agree, and the
/// one that decides when to stop would be the one nobody can see.
#[derive(Clone, Copy, Debug)]
struct BudgetMeter {
    budget: AdmittedBudget,
}

impl BudgetMeter {
    const fn new(budget: AdmittedBudget) -> Self {
        Self { budget }
    }

    /// Returns the stop, if charging one more cycle of `kind` would exceed a
    /// limit that is already met.
    const fn search_cycle_stop(
        self,
        kind: SearchCycleKind,
        work: &CandidateSelectionSearchWork,
    ) -> Option<BudgetStop> {
        let AdmittedBudget::SearchCycles(limits) = self.budget else {
            return None;
        };
        match limits {
            SearchCycleLimits::Total(limit) => {
                // Saturating rather than checked: the counters are `u64` and a
                // sum that saturates is already far past any limit, so the
                // answer is the same and no error path is invented for a state
                // that cannot arise before the limit fires.
                let used = work
                    .branching_cycles
                    .saturating_add(work.propagation_cycles);
                if used >= limit.get() {
                    Some(BudgetStop::SearchCycles(ExhaustedSearchCycleLimit::Total(
                        limit,
                    )))
                } else {
                    None
                }
            }
            SearchCycleLimits::Split {
                branching,
                propagation,
            } => match kind {
                SearchCycleKind::Branching => {
                    if work.branching_cycles >= branching.get() {
                        Some(BudgetStop::SearchCycles(
                            ExhaustedSearchCycleLimit::Branching(branching),
                        ))
                    } else {
                        None
                    }
                }
                SearchCycleKind::Propagation => {
                    if work.propagation_cycles >= propagation.get() {
                        Some(BudgetStop::SearchCycles(
                            ExhaustedSearchCycleLimit::Propagation(propagation),
                        ))
                    } else {
                        None
                    }
                }
            },
        }
    }

    const fn completed_assignment_stop(self, completed: u64) -> Option<BudgetStop> {
        match self.budget {
            AdmittedBudget::Assignments(limit) if completed >= limit.get() => {
                Some(BudgetStop::Assignments(limit))
            }
            AdmittedBudget::Assignments(_)
            | AdmittedBudget::Unbounded
            | AdmittedBudget::SearchCycles(_) => None,
        }
    }
}

/// A budget this backend has admitted.
///
/// Wall-clock budgets are refused before preparation, so the engine must never
/// see one — and the previous shape, which carried the whole `CpSolveBudget`,
/// had to *do something* with the case that cannot happen. It fabricated a
/// one-assignment stop, which would have published a limit no caller set. The
/// case is gone from the type instead.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AdmittedBudget {
    /// Run to a terminal result.
    Unbounded,
    /// Stop after this many complete assignments.
    Assignments(std::num::NonZeroU64),
    /// Stop on one or both search-cycle limits.
    SearchCycles(SearchCycleLimits),
}

impl AdmittedBudget {
    /// Admits a budget this backend can honour, or refuses it.
    pub(crate) const fn admit(budget: CpSolveBudget) -> Option<Self> {
        match budget {
            CpSolveBudget::Unbounded => Some(Self::Unbounded),
            CpSolveBudget::AssignmentLimit(limit) => Some(Self::Assignments(limit)),
            CpSolveBudget::SearchCycleLimit(limits) => Some(Self::SearchCycles(limits)),
            CpSolveBudget::TimeLimit(_) => None,
        }
    }
}

/// The counter each kind of cycle is charged to.
const fn cycle_counter(kind: SearchCycleKind) -> CandidateSelectionSearchWorkCounter {
    match kind {
        SearchCycleKind::Branching => CandidateSelectionSearchWorkCounter::BranchingCycles,
        SearchCycleKind::Propagation => CandidateSelectionSearchWorkCounter::PropagationCycles,
    }
}

pub(crate) fn solve(graph: &PreparedConflictGraph, options: SearchOptions) -> SearchOutcome {
    search::execute(graph, options)
}

#[cfg(feature = "search-study")]
pub(crate) fn solve_with_mac_support(
    graph: &PreparedConflictGraph,
    options: SearchOptions,
    work: &mut crate::mac_support_study::MacSupportWork,
) -> SearchOutcome {
    search::execute_with_mac_support(graph, options, work)
}

/// Immutable configuration for one conflict-graph traversal.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SearchOptions {
    budget: AdmittedBudget,
    requested: NonZeroUsize,
    inference: crate::backend::InferencePolicy,
    learning: LearnedNogoodPolicy,
    retention: CandidateSelectionContradictionRetention,
    pool_policy: constraint_solver_model::CandidateSelectionPoolPolicy,
    #[cfg(feature = "retention-study")]
    retention_mechanism: constraint_solver_model::AssignmentCoverageStudyMechanism,
}

impl SearchOptions {
    pub(crate) const fn new(
        budget: AdmittedBudget,
        requested: NonZeroUsize,
        inference: crate::backend::InferencePolicy,
        learning: LearnedNogoodPolicy,
        retention: CandidateSelectionContradictionRetention,
        pool_policy: constraint_solver_model::CandidateSelectionPoolPolicy,
    ) -> Self {
        Self {
            budget,
            requested,
            inference,
            learning,
            retention,
            pool_policy,
            #[cfg(feature = "retention-study")]
            retention_mechanism:
                constraint_solver_model::AssignmentCoverageStudyMechanism::Incremental,
        }
    }

    #[cfg(feature = "retention-study")]
    pub(crate) const fn with_retention_mechanism(
        mut self,
        mechanism: constraint_solver_model::AssignmentCoverageStudyMechanism,
    ) -> Self {
        self.retention_mechanism = mechanism;
        self
    }
}

/// Solves with clauses the engine did not derive already in the store.
///
/// Only the negative control for the governing solution-preservation law uses
/// this: seeding a clause obtained by dropping a literal from a sound one must
/// lose a solution, which is what proves the branch filter is live and the law
/// is not vacuous.
#[cfg(test)]
pub(crate) fn solve_with_seeded_nogoods(
    graph: &PreparedConflictGraph,
    options: SearchOptions,
    seeds: &[Vec<CandidateKey>],
) -> SearchOutcome {
    search::execute_with_seeded_nogoods(graph, options, seeds)
}
