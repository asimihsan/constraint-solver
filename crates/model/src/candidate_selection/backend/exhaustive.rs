// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive search engine for the small candidate-selection backend.

use std::num::NonZeroUsize;

use crate::{
    BackendEvidence, BackendSlot, CandidateSelectionCommonEvidence, CandidateSelectionOutcome,
    CandidateSelectionResidualEvidence, CandidateSelectionSearchTermination,
    CandidateSelectionSearchWork, CandidateSelectionTerminalCause, CpSolveBudget, EntityId,
    MultiLevelScore,
    candidate_selection::{
        AssignmentPoolEntry, BoundedCandidatePool, CandidateSelectionPoolRequest,
        CandidateSelectionSolution,
        backend_index::{CandidateKey, CandidateSelectionIndex},
    },
};

#[derive(Debug)]
pub(super) struct ExhaustiveSelectionSearch<'problem> {
    backend_slot: BackendSlot,
    index: &'problem CandidateSelectionIndex,
    max_assignments: Option<u64>,
    budget: CpSolveBudget,
    current: Vec<CandidateKey>,
    ranked: BoundedCandidatePool<RankedSelection>,
    feasible_count: usize,
    visited: u64,
    stopped_early: bool,
    score_error: Option<CandidateSelectionTerminalCause>,
    requested_solutions: NonZeroUsize,
    pool_request: CandidateSelectionPoolRequest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RankedSelection {
    candidates: Vec<CandidateKey>,
    score: MultiLevelScore,
    stable_key: StableAssignmentKey,
    dense_key: Vec<(usize, usize)>,
    choices: Vec<(usize, usize)>,
}

impl AssignmentPoolEntry for RankedSelection {
    fn pool_score(&self) -> i128 {
        i128::from(self.score.values()[1])
    }

    fn pool_canonical_key(&self) -> &[(usize, usize)] {
        &self.dense_key
    }

    fn pool_choices(&self) -> &[(usize, usize)] {
        &self.choices
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
struct StableAssignmentKey(Vec<(EntityId, EntityId)>);

impl<'problem> ExhaustiveSelectionSearch<'problem> {
    pub(super) fn new(
        backend_slot: BackendSlot,
        index: &'problem CandidateSelectionIndex,
        max_assignments: Option<u64>,
        budget: CpSolveBudget,
        pool_request: CandidateSelectionPoolRequest,
    ) -> Self {
        Self {
            backend_slot,
            index,
            max_assignments,
            budget,
            current: Vec::with_capacity(index.stats().item_count),
            ranked: BoundedCandidatePool::new(pool_request.capacity(), pool_request.policy()),
            feasible_count: 0,
            visited: 0,
            stopped_early: false,
            score_error: None,
            requested_solutions: pool_request.capacity(),
            pool_request,
        }
    }

    pub(super) fn enumerate(&mut self, item_index: usize) {
        if self.stopped_early {
            return;
        }

        if item_index == self.index.stats().item_count {
            self.visit_current();
            return;
        }

        let Some(item) = self.index.canonical_item_key_at(item_index) else {
            return;
        };
        for candidate in self.index.canonical_candidate_keys_for_item(item) {
            self.current.push(*candidate);
            self.enumerate(item_index + 1);
            self.current.pop();
            if self.stopped_early {
                return;
            }
        }
    }

    fn visit_current(&mut self) {
        if self
            .max_assignments
            .is_some_and(|max_assignments| self.visited >= max_assignments)
        {
            self.stopped_early = true;
            return;
        }
        self.visited = self.visited.saturating_add(1);

        if !self.index.conflicts_hold_for_keys(&self.current) {
            return;
        }

        let score = match self.index.score_candidate_keys(&self.current) {
            Ok(score) => score,
            Err(_error) => {
                self.score_error = Some(CandidateSelectionTerminalCause::ObjectiveEvaluation {
                    term_count: self.index.costs().len() + self.index.tuple_costs().len(),
                });
                self.stopped_early = true;
                return;
            }
        };
        self.feasible_count = self.feasible_count.saturating_add(1);
        let ranked = RankedSelection {
            candidates: self.current.clone(),
            score,
            stable_key: stable_assignment_key(self.index, &self.current),
            dense_key: dense_assignment_key(self.index, &self.current),
            choices: dense_assignment_key(self.index, &self.current),
        };
        self.ranked.offer(ranked);
    }

    pub(super) fn into_outcome(self) -> CandidateSelectionOutcome {
        let terminal = self.selection_terminal();
        let (ranked, retention_stats) = self.ranked.into_sorted();
        let work = CandidateSelectionSearchWork::builder()
            .completed_assignments(self.visited)
            .pool_comparisons(retention_stats.comparisons)
            .pool_eviction_evaluations(retention_stats.eviction_evaluations)
            .pool_coverage_replacements(retention_stats.coverage_replacements)
            .pool_hamming_evaluations(retention_stats.hamming_evaluations)
            .pool_hamming_coordinates(retention_stats.hamming_coordinates)
            .build();
        let backend_failed = self.score_error.is_some();
        let completed_common = CandidateSelectionCommonEvidence::terminated_with_work()
            .backend(self.backend_slot)
            .problem_shape(self.index.problem_shape())
            .pool_request(self.pool_request)
            .budget(self.budget)
            .termination(terminal.search_termination(self.budget))
            .work(work)
            .call();
        let common = if backend_failed {
            completed_common.into_backend_failed()
        } else {
            completed_common
        };
        if let Some(cause) = self.score_error {
            let backend = self.backend_slot;
            return CandidateSelectionOutcome::unknown_without_solution_from_common()
                .problem(self.index.problem().name.as_str())
                .common(common)
                .residual_evidence(CandidateSelectionResidualEvidence::one(
                    BackendEvidence::CandidateSelectionTerminalCause { backend, cause },
                ))
                .call();
        }
        let mut solutions = Vec::with_capacity(ranked.len());
        for (rank_index, solution) in ranked.iter().enumerate() {
            let rank = match u64::try_from(rank_index) {
                Ok(rank) => rank,
                Err(_error) => {
                    let backend = self.backend_slot;
                    let cause = CandidateSelectionTerminalCause::CandidateRankOutOfRange {
                        operands: crate::PortableRankOverflowOperands::from_source_index(
                            rank_index,
                            0,
                            u64::MAX,
                        ),
                    };
                    return CandidateSelectionOutcome::unknown_without_solution_from_common()
                        .problem(self.index.problem().name.as_str())
                        .common(common.into_backend_failed())
                        .residual_evidence(CandidateSelectionResidualEvidence::one(
                            BackendEvidence::CandidateSelectionTerminalCause { backend, cause },
                        ))
                        .call();
                }
            };
            solutions.push(CandidateSelectionSolution {
                assignment: self
                    .index
                    .assignment_from_candidate_keys(&solution.candidates),
                score: solution.score.clone(),
                rank,
            });
        }
        let requested = self.requested_solutions;
        let problem = self.index.problem().name.as_str();
        match terminal {
            ExhaustiveTerminal::Optimal => retained_outcome(
                RetainedTerminal::Optimal,
                problem,
                common,
                requested,
                self.feasible_count,
                solutions,
            ),
            ExhaustiveTerminal::Feasible => retained_outcome(
                RetainedTerminal::Feasible,
                problem,
                common,
                requested,
                self.feasible_count,
                solutions,
            ),
            ExhaustiveTerminal::Infeasible => CandidateSelectionOutcome::infeasible_from_common()
                .problem(problem)
                .common(common)
                .residual_evidence(CandidateSelectionResidualEvidence::none())
                .call(),
            ExhaustiveTerminal::Unknown => {
                CandidateSelectionOutcome::unknown_without_solution_from_common()
                    .problem(problem)
                    .common(common)
                    .residual_evidence(CandidateSelectionResidualEvidence::none())
                    .call()
            }
        }
    }

    const fn selection_terminal(&self) -> ExhaustiveTerminal {
        match (!self.ranked.is_empty(), self.stopped_early) {
            (true, true) => ExhaustiveTerminal::Feasible,
            (true, false) => ExhaustiveTerminal::Optimal,
            (false, true) => ExhaustiveTerminal::Unknown,
            (false, false) => ExhaustiveTerminal::Infeasible,
        }
    }
}

#[derive(Clone, Copy)]
enum RetainedTerminal {
    Optimal,
    Feasible,
}

fn retained_outcome(
    terminal: RetainedTerminal,
    problem: &str,
    common: CandidateSelectionCommonEvidence,
    requested: NonZeroUsize,
    observed: usize,
    solutions: Vec<CandidateSelectionSolution>,
) -> CandidateSelectionOutcome {
    let backend = common.backend();
    let mut solution_iter = solutions.into_iter();
    let Some(first_solution) = solution_iter.next() else {
        let cause = CandidateSelectionTerminalCause::InternalFailure {
            requested: requested.get(),
            retained: 0,
            observed,
        };
        return CandidateSelectionOutcome::unknown_without_solution_from_common()
            .problem(problem)
            .common(common.into_backend_failed())
            .residual_evidence(CandidateSelectionResidualEvidence::one(
                BackendEvidence::CandidateSelectionTerminalCause { backend, cause },
            ))
            .call();
    };
    let remaining_solutions = solution_iter.collect::<Vec<_>>();
    match terminal {
        RetainedTerminal::Optimal => CandidateSelectionOutcome::optimal_from_common()
            .problem(problem)
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::none())
            .observed_solutions(observed)
            .solutions((first_solution, remaining_solutions).into())
            .call(),
        RetainedTerminal::Feasible => CandidateSelectionOutcome::feasible_from_common()
            .problem(problem)
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::none())
            .observed_solutions(observed)
            .solutions((first_solution, remaining_solutions).into())
            .call(),
    }
}

#[derive(Clone, Copy)]
enum ExhaustiveTerminal {
    Optimal,
    Feasible,
    Infeasible,
    Unknown,
}

impl ExhaustiveTerminal {
    const fn search_termination(
        self,
        budget: CpSolveBudget,
    ) -> CandidateSelectionSearchTermination {
        match self {
            Self::Feasible | Self::Unknown => match budget {
                CpSolveBudget::AssignmentLimit(limit) => {
                    CandidateSelectionSearchTermination::AssignmentBudgetExhausted { limit }
                }
                CpSolveBudget::Unbounded
                | CpSolveBudget::SearchCycleLimit(_)
                | CpSolveBudget::TimeLimit(_) => {
                    CandidateSelectionSearchTermination::FrontierExhausted
                }
            },
            Self::Optimal | Self::Infeasible => {
                CandidateSelectionSearchTermination::FrontierExhausted
            }
        }
    }
}

fn stable_assignment_key(
    index: &CandidateSelectionIndex,
    selected: &[CandidateKey],
) -> StableAssignmentKey {
    StableAssignmentKey(index.canonical_assignment_key(selected))
}

fn dense_assignment_key(
    index: &CandidateSelectionIndex,
    selected: &[CandidateKey],
) -> Vec<(usize, usize)> {
    let mut item_ranks = vec![0; index.item_count()];
    for (rank, item) in index.canonical_item_keys().enumerate() {
        item_ranks[item.index()] = rank;
    }
    let mut candidate_ranks = vec![0; index.stats().candidate_count];
    for item in index.canonical_item_keys() {
        for (rank, candidate) in index
            .canonical_candidate_keys_for_item(item)
            .iter()
            .enumerate()
        {
            candidate_ranks[candidate.global_index()] = rank;
        }
    }
    let mut key = selected
        .iter()
        .map(|candidate| {
            (
                item_ranks[candidate.item().index()],
                candidate_ranks[candidate.global_index()],
            )
        })
        .collect::<Vec<_>>();
    key.sort_unstable();
    key
}
