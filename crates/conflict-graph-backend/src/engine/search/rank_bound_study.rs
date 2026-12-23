// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark-only exact ranked search over the ordinary conflict-graph DFS.

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_model::{
    BackendEvidence, CandidateCost, CandidateSelectionBackendFailurePhase,
    CandidateSelectionContradictionRetention, CandidateSelectionPoolPolicy,
    CandidateSelectionProblem, CandidateSelectionSearchWork, CandidateSelectionSolution,
    CandidateSelectionSolveRequest, CandidateSelectionValidationCause,
    CandidateSelectionValidationError, CandidateTupleCost, CpSolveBudget,
    ExhaustedSearchCycleLimit,
};
use serde::Serialize;

use super::{
    PreparedConflictGraph, SearchFailure, SearchTerminal, SearchWorkspace, drive, outcome,
    prepare_workspace,
};
use crate::backend::{InferencePolicy, unsupported_objective, unsupported_tuple_objective};
use crate::engine::{AdmittedBudget, BudgetStop, SearchInvariant, SearchOptions};
use crate::learning::LearnedNogoodPolicy;
use crate::preparation::{PrepareError, PrepareOutcome};

/// Traversal policy for comparing both arms of one compiled executable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum RankBoundStrategy {
    /// Run the ordinary exhaustive scored DFS.
    Exhaustive,
    /// Run the same DFS with admissible rank pruning.
    BranchAndBound,
}

/// Reason a scored study arm stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum RankBoundStudyStop {
    /// The ordinary frontier was exhausted, with no branches discarded by rank.
    FrontierExhausted,
    /// All branches were resolved, and at least one was discarded by rank.
    RankBoundProved,
    /// An unresolved complete assignment encountered the assignment limit.
    AssignmentBudgetExhausted(NonZeroU64),
    /// An unresolved search operation encountered its cycle limit.
    SearchCycleBudgetExhausted(ExhaustedSearchCycleLimit),
}

/// Rank-bound work, kept separate from the ordinary search meter.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct RankBoundWork {
    /// Number of propagated, non-leaf nodes at which a rank bound was evaluated.
    pub evaluations: u64,
    /// Number of those nodes whose complete subtree was discarded.
    pub pruned_subtrees: u64,
}

/// Study evidence with its own stop vocabulary. It is never a production pool report.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RankBoundStudyReport {
    /// Actual study stop.
    pub stop: RankBoundStudyStop,
    /// Solutions retained by the canonical pool, in score/key order.
    pub solutions: Vec<CandidateSelectionSolution>,
    /// Work counted by the existing traversal, including observed assignments.
    pub traversal_work: CandidateSelectionSearchWork,
    /// Extra work done by the rank bound.
    pub bound_work: RankBoundWork,
}

/// An ineligible or failed scored study arm.
#[derive(Debug, thiserror::Error)]
pub enum RankBoundStudyError {
    /// This study requires a canonical pool.
    #[error("rank study requires canonical retention, got {0:?}")]
    Retention(CandidateSelectionPoolPolicy),
    /// This study measures scored models only.
    #[error("rank study requires an encoded objective in {0:?}")]
    ObjectiveRequired(Box<CandidateSelectionProblem>),
    /// The ordinary conflict-graph backend rejects this budget.
    #[error("rank study cannot admit budget {0:?}")]
    Budget(CpSolveBudget),
    /// The encoded unary contribution is outside the backend's supported range.
    #[error("rank study cannot admit negative unary cost {0:?}")]
    Unary(Box<CandidateCost>),
    /// The encoded tuple contribution is outside the backend's supported range.
    #[error("rank study cannot admit negative tuple cost {0:?}")]
    Tuple(Box<CandidateTupleCost>),
    /// Preparing a validated conflict graph failed.
    #[error(transparent)]
    Preparation(#[from] PrepareError),
    /// The ordinary traversal reported a typed failure.
    #[error("rank study traversal failed: {0:?}")]
    Search(Box<BackendEvidence>),
    /// Traversal hit a goal available only to unscored requests.
    #[error(
        "scored search unexpectedly used an unscored goal: requested {requested}, observed {observed}"
    )]
    UnscoredGoal {
        /// Requested pool capacity.
        requested: NonZeroUsize,
        /// Assignments observed before the unexpected stop.
        observed: u64,
    },
    /// A retained evaluated assignment could not be published.
    #[error(transparent)]
    Solution(#[from] CandidateSelectionValidationError),
    /// A retained rank did not fit the solver's normal portable rank type.
    #[error("retained rank {0} exceeds the report's portable rank type")]
    Rank(usize),
}

/// Run a scored canonical request under one arm of the study. Call with an
/// equivalent validated request and the other strategy for a same-build comparison.
pub fn solve(
    request: CandidateSelectionSolveRequest,
    strategy: RankBoundStrategy,
) -> Result<RankBoundStudyReport, RankBoundStudyError> {
    let requested_budget = request.budget();
    let budget = AdmittedBudget::admit(requested_budget)
        .ok_or(RankBoundStudyError::Budget(requested_budget))?;
    let pool = request.pool();
    if pool.policy() != CandidateSelectionPoolPolicy::CanonicalAssignmentOrder {
        return Err(RankBoundStudyError::Retention(pool.policy()));
    }
    let index = request.model().index();
    if index.costs().is_empty() && index.tuple_costs().is_empty() {
        return Err(RankBoundStudyError::ObjectiveRequired(Box::new(
            index.problem().clone(),
        )));
    }
    if let Some(cost) = unsupported_objective(index) {
        return Err(RankBoundStudyError::Unary(Box::new(cost.clone())));
    }
    if let Some(tuple) = unsupported_tuple_objective(index) {
        return Err(RankBoundStudyError::Tuple(Box::new(tuple.cost().clone())));
    }
    let graph = match PreparedConflictGraph::prepare(request.into_model().into_index())? {
        PrepareOutcome::Ready(graph) => graph,
        PrepareOutcome::Infeasible(_) => {
            return Ok(RankBoundStudyReport {
                stop: RankBoundStudyStop::FrontierExhausted,
                solutions: Vec::new(),
                traversal_work: CandidateSelectionSearchWork::default(),
                bound_work: RankBoundWork::default(),
            });
        }
    };
    let mut workspace = prepare_workspace(
        &graph,
        SearchOptions::new(
            budget,
            pool.capacity(),
            InferencePolicy::SingletonClosure,
            LearnedNogoodPolicy::DEFAULT,
            CandidateSelectionContradictionRetention::FirstObserved,
            pool.policy(),
        ),
    );
    if strategy == RankBoundStrategy::BranchAndBound {
        workspace.rank_bound = Some(RankBoundState::new(pool.capacity(), graph.item_order.len()));
    }
    let traversal_stop = drive(&mut workspace, &graph);
    let bound_work = workspace
        .rank_bound
        .take()
        .map_or_else(RankBoundWork::default, |state| state.work);
    let (terminal, ranked, _, traversal_work, _) = outcome(workspace, traversal_stop).into_parts();
    let stop = match terminal {
        SearchTerminal::Exhausted if bound_work.pruned_subtrees > 0 => {
            RankBoundStudyStop::RankBoundProved
        }
        SearchTerminal::Exhausted => RankBoundStudyStop::FrontierExhausted,
        SearchTerminal::BudgetExhausted(BudgetStop::Assignments(limit)) => {
            RankBoundStudyStop::AssignmentBudgetExhausted(limit)
        }
        SearchTerminal::BudgetExhausted(BudgetStop::SearchCycles(limit)) => {
            RankBoundStudyStop::SearchCycleBudgetExhausted(limit)
        }
        SearchTerminal::Failed(failure) => {
            return Err(RankBoundStudyError::Search(Box::new(
                crate::report::study_failure_evidence(
                    CandidateSelectionBackendFailurePhase::Search,
                    failure,
                ),
            )));
        }
        SearchTerminal::GoalSatisfied | SearchTerminal::MoreSolutionsExist => {
            return Err(RankBoundStudyError::UnscoredGoal {
                requested: pool.capacity(),
                observed: traversal_work.completed_assignments,
            });
        }
    };
    let solutions = ranked
        .into_iter()
        .enumerate()
        .map(|(rank, solution)| {
            let (assignment, score) = graph
                .index
                .materialize_evaluated_selection(&solution.into_parts())?;
            Ok(CandidateSelectionSolution {
                assignment,
                score,
                rank: u64::try_from(rank).map_err(|_source| RankBoundStudyError::Rank(rank))?,
            })
        })
        .collect::<Result<Vec<_>, RankBoundStudyError>>()?;
    Ok(RankBoundStudyReport {
        stop,
        solutions,
        traversal_work,
        bound_work,
    })
}

pub(super) struct RankBoundState {
    requested: NonZeroUsize,
    minimum_key: Vec<(usize, usize)>,
    work: RankBoundWork,
}

impl RankBoundState {
    fn new(requested: NonZeroUsize, items: usize) -> Self {
        Self {
            requested,
            minimum_key: Vec::with_capacity(items),
            work: RankBoundWork::default(),
        }
    }

    // The DFS visits each feasible assignment once. For K>1, an actual extra
    // visit proves multiplicity even if the extra encounter enters the pool.
    fn can_bound(&self, observed: usize) -> bool {
        if self.requested == NonZeroUsize::MIN {
            observed > 0
        } else {
            observed > self.requested.get()
        }
    }
}

impl SearchWorkspace {
    pub(super) fn prune_by_rank_bound(
        &mut self,
        graph: &PreparedConflictGraph,
    ) -> Result<bool, SearchFailure> {
        let Some(bound) = self.rank_bound.as_mut() else {
            return Ok(false);
        };
        if !bound.can_bound(self.observed_solutions) {
            return Ok(false);
        }
        // The item order is the pool key order. The independently least live
        // candidate is valid as a lower bound even if not all minima coexist.
        bound.minimum_key.clear();
        let mut score_bound = 0_i128;
        for (rank, item) in graph.item_order.iter().copied().enumerate() {
            let domain = self.state.domain(item.index());
            let mut live = graph
                .index
                .canonical_candidate_keys_for_item(item)
                .iter()
                .filter(|candidate| domain.contains(candidate.index()));
            let first = live.next().ok_or_else(|| {
                SearchFailure::InvariantViolation(SearchInvariant::EmptyDomain {
                    item: item.index(),
                })
            })?;
            bound
                .minimum_key
                .push((rank, self.stable_candidate_rank[first.global_index()]));
            let unary = live.fold(
                graph.index.unary_contribution(*first),
                |minimum, candidate| minimum.min(graph.index.unary_contribution(*candidate)),
            );
            score_bound = add_lower_bound_term(score_bound, unary)?;
        }
        for tuple in graph.index.tuple_costs() {
            if tuple.candidates().iter().all(|candidate| {
                self.state.domain(candidate.item().index()).singleton() == Some(candidate.index())
            }) {
                score_bound = add_lower_bound_term(score_bound, tuple.cost().contribution())?;
            }
        }
        let prune = self
            .ranked
            .compare_canonical_cutoff(score_bound, &bound.minimum_key)
            .is_some_and(|ordering| !ordering.is_lt());
        // A bound is tested at most once per charged candidate trial. The
        // witness requirement makes evaluation at the root unreachable, and
        // the traversal checks candidate-trial overflow before we get here.
        bound.work.evaluations += 1;
        bound.work.pruned_subtrees += u64::from(prune);
        Ok(prune)
    }
}

fn add_lower_bound_term(score: i128, term: i128) -> Result<i128, SearchFailure> {
    score
        .checked_add(term)
        .ok_or(SearchFailure::ScoreValidation(
            CandidateSelectionValidationCause::ObjectiveOverflow,
        ))
}
