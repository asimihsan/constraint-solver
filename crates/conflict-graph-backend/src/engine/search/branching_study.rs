// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark-only variable ordering under full canonical single-result proof.

use std::{cmp::Reverse, num::NonZeroUsize};

use constraint_solver_model::{
    BackendEvidence, CandidateCost, CandidateSelectionAssignment,
    CandidateSelectionBackendFailurePhase, CandidateSelectionContradictionRetention,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest,
    CandidateSelectionSearchTermination, CandidateSelectionSearchWork, CandidateSelectionSolution,
    CandidateSelectionSolveRequest, CandidateSelectionValidationError, CandidateTupleCost,
    CpSolveBudget,
    candidate_selection::backend_index::{DenseObjectiveScore, ItemKey},
};
use serde::Serialize;
use thiserror::Error;

use super::{SearchTerminal, drive, outcome, prepare_workspace};
use crate::{
    backend::{InferencePolicy, unsupported_objective, unsupported_tuple_objective},
    engine::{AdmittedBudget, SearchOptions},
    learning::LearnedNogoodPolicy,
    preparation::{PrepareError, PrepareOutcome, PreparedConflictGraph},
    report,
    state::{DomainStateKind, SearchState},
};

#[path = "branching_study/failure_weights.rs"]
mod failure_weights;
pub use failure_weights::FailureWeightingWork;
use failure_weights::FailureWeights;

#[cfg(test)]
#[path = "branching_study/tests.rs"]
mod tests;

/// Selects the next item while candidate values remain in canonical order.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BranchingStrategy {
    /// Traverse items in canonical public-ID order.
    Canonical,
    /// Prefer the smallest live open domain and break ties by public ID.
    MinimumRemainingValues,
    /// Break minimum-domain ties by most distinct effective open neighbors.
    EffectiveDegree,
    /// Break minimum-domain ties by effective open neighbors weighted by prior pair wipeouts.
    FailureWeightedEffectiveDegree,
    /// Prefer the last item whose trial contradicted propagation, then use canonical order.
    LastConflict,
}

/// The first feasible leaf in traversal order, for diagnostics.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FirstFeasibleLeaf {
    /// Actual encountered assignment.
    pub assignment: CandidateSelectionAssignment,
    /// Exact evaluated soft objective used by the solver's pool.
    pub cost: i128,
    /// Branching cycles charged by the time this leaf was reached.
    pub branching_cycles: u64,
    /// Propagation cycles charged by the time this leaf was reached.
    pub propagation_cycles: u64,
}

/// The completed proof from the study, separate from first-feasible diagnostics.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BranchingStudyProof {
    /// Preparation proved an empty exact-one domain.
    PreparationInfeasible,
    /// The frontier was exhausted without a feasible leaf.
    FrontierInfeasible,
    /// Exhaustion proved the highest-ranked solution under the canonical key.
    FrontierOptimal(Box<CandidateSelectionSolution>),
}

/// Deterministic study evidence from one fully proved single-result request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(
    test,
    expect(
        clippy::partial_pub_fields,
        reason = "only the nonserialized test trace is private"
    )
)]
pub struct BranchingStudyReport {
    /// Resolved mechanism for this solve.
    pub strategy: BranchingStrategy,
    /// Complete canonical proof.
    pub proof: BranchingStudyProof,
    /// Encounter order evidence, which carries no rank or proof.
    pub first_feasible: Option<FirstFeasibleLeaf>,
    /// Full traversal work, including the distinct feasible leaves visited.
    pub traversal_work: CandidateSelectionSearchWork,
    /// Failures and learned weights for the failure-weighted arm.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_weighting: Option<FailureWeightingWork>,
    #[cfg(test)]
    #[serde(skip)]
    trace: BranchingTrace,
}

#[cfg(test)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct BranchingTrace {
    decisions: Vec<constraint_solver_model::EntityId>,
    leaves: Vec<CandidateSelectionAssignment>,
}

/// A request or traversal that cannot produce the study's complete proof.
#[derive(Debug, Error)]
pub enum BranchingStudyError {
    /// The experiment requires an unbounded canonical single-result request.
    #[error(
        "branching study requires an unbounded canonical single-result request, got {pool:?} with {budget:?}"
    )]
    Request {
        /// Original retention and capacity.
        pool: CandidateSelectionPoolRequest,
        /// Original requested budget.
        budget: CpSolveBudget,
    },
    /// The unary cost is outside the graph backend's admitted objective.
    #[error("branching study cannot admit negative unary cost {0:?}")]
    Unary(Box<CandidateCost>),
    /// The tuple cost is outside the graph backend's admitted objective.
    #[error("branching study cannot admit negative tuple cost {0:?}")]
    Tuple(Box<CandidateTupleCost>),
    /// An inconsistency prevented graph preparation.
    #[error(transparent)]
    Preparation(#[from] PrepareError),
    /// The traversal failed with typed backend evidence.
    #[error("branching study traversal failed: {0:?}")]
    Search(Box<BackendEvidence>),
    /// Traversal stopped before full proof under an unbounded request.
    #[error("branching study stopped before proving the full frontier: {0:?}")]
    Incomplete(CandidateSelectionSearchTermination),
    /// The canonical rank could not be materialized.
    #[error(transparent)]
    Solution(#[from] CandidateSelectionValidationError),
}

/// Compares variable ordering on one unbounded canonical single-result request.
///
/// All strategies use singleton closure and canonical value order, with
/// learning disabled. Each exhausts the frontier, including the canonical
/// control. First-feasible diagnostics do not determine the ranked result.
///
/// # Errors
///
/// Returns the original request operands for an incompatible pool or budget,
/// or typed evidence for an unsupported objective or backend failure.
pub fn solve(
    request: CandidateSelectionSolveRequest,
    strategy: BranchingStrategy,
) -> Result<BranchingStudyReport, BranchingStudyError> {
    let pool = request.pool();
    let budget = request.budget();
    if budget != CpSolveBudget::Unbounded
        || pool.capacity() != NonZeroUsize::MIN
        || pool.policy() != CandidateSelectionPoolPolicy::CanonicalAssignmentOrder
    {
        return Err(BranchingStudyError::Request { pool, budget });
    }
    let index = request.model().index();
    if let Some(cost) = unsupported_objective(index) {
        return Err(BranchingStudyError::Unary(Box::new(cost.clone())));
    }
    if let Some(cost) = unsupported_tuple_objective(index) {
        return Err(BranchingStudyError::Tuple(Box::new(cost.cost().clone())));
    }
    let graph = match PreparedConflictGraph::prepare(request.into_model().into_index())? {
        PrepareOutcome::Ready(graph) => graph,
        PrepareOutcome::Infeasible(_) => {
            return Ok(BranchingStudyReport {
                strategy,
                proof: BranchingStudyProof::PreparationInfeasible,
                first_feasible: None,
                traversal_work: CandidateSelectionSearchWork::default(),
                failure_weighting: (strategy == BranchingStrategy::FailureWeightedEffectiveDegree)
                    .then(|| FailureWeights::default().work()),
                #[cfg(test)]
                trace: BranchingTrace::default(),
            });
        }
    };
    let mut workspace = prepare_workspace(
        &graph,
        SearchOptions::new(
            AdmittedBudget::Unbounded,
            pool.capacity(),
            InferencePolicy::SingletonClosure,
            LearnedNogoodPolicy::Disabled,
            CandidateSelectionContradictionRetention::FirstObserved,
            pool.policy(),
        ),
    );
    workspace.canonical_goal = None;
    workspace.branching_study = Some(BranchingState::new(strategy, graph.item_order.len()));
    let stopped = drive(&mut workspace, &graph);
    #[cfg(test)]
    let trace = workspace
        .branching_study
        .as_mut()
        .map_or_else(BranchingTrace::default, |study| {
            std::mem::take(&mut study.trace)
        });
    let study = workspace.branching_study.take();
    let failure_weighting = study.as_ref().and_then(BranchingState::failure_work);
    let first_feasible = study.and_then(|retained| retained.first_feasible);
    let (terminal, ranked, _, traversal_work, _) = outcome(workspace, stopped).into_parts();
    let proof = match terminal {
        SearchTerminal::Exhausted => {
            if let Some(best) = ranked.into_iter().next() {
                let (assignment, score) = graph
                    .index
                    .materialize_evaluated_selection(&best.into_parts())?;
                BranchingStudyProof::FrontierOptimal(Box::new(CandidateSelectionSolution {
                    assignment,
                    score,
                    rank: 0,
                }))
            } else {
                BranchingStudyProof::FrontierInfeasible
            }
        }
        SearchTerminal::Failed(failure) => {
            return Err(BranchingStudyError::Search(Box::new(
                report::study_failure_evidence(
                    CandidateSelectionBackendFailurePhase::Search,
                    failure,
                ),
            )));
        }
        SearchTerminal::GoalSatisfied
        | SearchTerminal::MoreSolutionsExist
        | SearchTerminal::BudgetExhausted(_) => {
            return Err(BranchingStudyError::Incomplete(
                report::study_search_termination(terminal),
            ));
        }
    };
    Ok(BranchingStudyReport {
        strategy,
        proof,
        first_feasible,
        traversal_work,
        failure_weighting,
        #[cfg(test)]
        trace,
    })
}

pub(super) struct BranchingState {
    strategy: BranchingStrategy,
    first_feasible: Option<FirstFeasibleLeaf>,
    effective_neighbors: Vec<bool>,
    failure_weights: Option<FailureWeights>,
    last_conflict_rank: Option<usize>,
    #[cfg(test)]
    trace: BranchingTrace,
}

impl BranchingState {
    fn new(strategy: BranchingStrategy, item_count: usize) -> Self {
        let effective_neighbors = if matches!(
            strategy,
            BranchingStrategy::EffectiveDegree | BranchingStrategy::FailureWeightedEffectiveDegree
        ) {
            vec![false; item_count]
        } else {
            Vec::new()
        };
        Self {
            strategy,
            first_feasible: None,
            effective_neighbors,
            failure_weights: (strategy == BranchingStrategy::FailureWeightedEffectiveDegree)
                .then(FailureWeights::default),
            last_conflict_rank: None,
            #[cfg(test)]
            trace: BranchingTrace::default(),
        }
    }

    pub(super) fn is_dynamic(&self) -> bool {
        self.strategy != BranchingStrategy::Canonical
    }

    pub(super) fn select(
        &mut self,
        graph: &PreparedConflictGraph,
        state: &SearchState,
    ) -> Option<(usize, ItemKey)> {
        if self.strategy == BranchingStrategy::LastConflict {
            let is_open =
                |item: ItemKey| state.domain(item.index()).kind() == DomainStateKind::Open;
            if let Some(rank) = self.last_conflict_rank {
                let item = graph.item_order[rank];
                if is_open(item) {
                    return Some((rank, item));
                }
            }
            return graph
                .item_order
                .iter()
                .copied()
                .enumerate()
                .find(|(_, item)| is_open(*item));
        }
        let open = graph
            .item_order
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(rank, item)| {
                state
                    .domain(item.index())
                    .open_cardinality()
                    .map(|size| (rank, item, size))
            });
        let (canonical_rank, canonical_item, minimum) =
            open.clone().min_by_key(|(_, _, size)| *size)?;
        if matches!(
            self.strategy,
            BranchingStrategy::EffectiveDegree | BranchingStrategy::FailureWeightedEffectiveDegree
        ) {
            let tied = open
                .filter(|(_, _, size)| *size == minimum)
                .map(|(rank, item, _)| (rank, item));
            return tied
                .min_by_key(|(_, item)| Reverse(self.effective_degree(graph, state, *item)));
        }
        Some((canonical_rank, canonical_item))
    }

    fn effective_degree(
        &mut self,
        graph: &PreparedConflictGraph,
        state: &SearchState,
        item: ItemKey,
    ) -> u64 {
        self.effective_neighbors.fill(false);
        let source = state.domain(item.index());
        let mut degree = 0_u64;
        for (ordinal, neighbors) in graph.masks[item.index()].iter().enumerate() {
            if !source.contains(ordinal) {
                continue;
            }
            for neighbor in neighbors {
                let position = neighbor.item.index();
                let target = state.domain(position);
                if !self.effective_neighbors[position]
                    && target.kind() == DomainStateKind::Open
                    && target.intersection_count(&neighbor.candidates) > 0
                {
                    self.effective_neighbors[position] = true;
                    let weight = self
                        .failure_weights
                        .as_ref()
                        .map_or(1, |weights| weights.weight(item, neighbor.item));
                    degree = degree.saturating_add(weight);
                }
            }
        }
        degree
    }

    pub(super) fn record_failed_trial(&mut self, rank: usize) {
        if self.strategy == BranchingStrategy::LastConflict {
            self.last_conflict_rank = Some(rank);
        }
    }

    pub(super) fn record_pair_wipeout(&mut self, source: ItemKey, target: ItemKey) {
        if let Some(weights) = self.failure_weights.as_mut() {
            weights.record(source, target);
        }
    }

    fn failure_work(&self) -> Option<FailureWeightingWork> {
        self.failure_weights.as_ref().map(FailureWeights::work)
    }

    pub(super) fn record_first_leaf(
        &mut self,
        graph: &PreparedConflictGraph,
        evaluated: &DenseObjectiveScore<'_, '_, '_>,
        work: &CandidateSelectionSearchWork,
    ) {
        self.first_feasible = Some(FirstFeasibleLeaf {
            assignment: graph
                .index
                .assignment_from_candidate_keys(evaluated.selected()),
            cost: evaluated.score(),
            branching_cycles: work.branching_cycles,
            propagation_cycles: work.propagation_cycles,
        });
    }

    #[cfg(test)]
    pub(super) fn record_decision(&mut self, graph: &PreparedConflictGraph, item: ItemKey) {
        self.trace.decisions.push(graph.index.item_id(item).clone());
    }

    #[cfg(test)]
    pub(super) fn record_leaf(
        &mut self,
        graph: &PreparedConflictGraph,
        evaluated: &DenseObjectiveScore<'_, '_, '_>,
    ) {
        self.trace.leaves.push(
            graph
                .index
                .assignment_from_candidate_keys(evaluated.selected()),
        );
    }
}
