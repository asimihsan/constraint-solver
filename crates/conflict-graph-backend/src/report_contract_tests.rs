// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
use constraint_solver_model::{
    BackendEvidence, CandidateConflict, CandidateRef, CandidateSelectionBackendFailurePhase,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolStatus,
    CandidateSelectionProblem, CandidateSelectionSearchWork, CandidateSelectionStatus,
    CpSolveBudget, SolveBudgetScope,
};

use super::{ReportContext, from_search, preparation_error_pool};

use crate::backend::InferencePolicy;
use crate::engine::{RetainedDenseContradiction, SearchOutcome, SearchTerminal};
use crate::learning::LearnedNogoodPolicy;
use crate::preparation::{PrepareError, PrepareInvariant, PrepareOutcome};

fn context(
    index: &CandidateSelectionIndex,
    budget: CpSolveBudget,
    requested: NonZeroUsize,
) -> ReportContext<'_> {
    ReportContext::builder()
        .index(index)
        .budget(budget)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            requested,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
}

#[test]
fn preparation_failures_remain_unknown_for_single_and_pool_requests() {
    let problem = CandidateSelectionProblem::new("preparation-failure");
    let causes = [
        PrepareInvariant::MissingItem { item: 0 },
        PrepareInvariant::CandidateOrdinal {
            item: 0,
            ordinal: 0,
        },
        PrepareInvariant::SharedItemKey { left: 0, right: 0 },
        PrepareInvariant::MissingSingleton { item: 0 },
    ];
    for cause in causes {
        for requested in [NonZeroUsize::MIN, NonZeroUsize::new(2).expect("two")] {
            let report = preparation_error_pool(
                PrepareError::InternalInvariant {
                    index: Box::new(CandidateSelectionIndex::new(&problem).expect("valid index")),
                    cause,
                },
                CpSolveBudget::Unbounded,
                constraint_solver_model::CandidateSelectionPoolRequest::new(
                    requested,
                    constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                ),
            )
            .into_pool_report();
            assert_eq!(report.status(), CandidateSelectionStatus::Unknown);
            assert_eq!(
                report.pool_status(),
                if requested.get() == 1 {
                    CandidateSelectionPoolStatus::SingleCandidate
                } else {
                    CandidateSelectionPoolStatus::Truncated
                }
            );
            assert!(report.evidence().iter().any(|evidence| matches!(
                evidence,
                BackendEvidence::CandidateSelectionBackendFailureCause {
                    phase: CandidateSelectionBackendFailurePhase::Preparation,
                    ..
                }
            )));
        }
    }
}

#[test]
fn budget_scope_evidence_follows_budget_family() {
    let problem = CandidateSelectionProblem::new("budget-scope");
    let index = CandidateSelectionIndex::new(&problem).expect("valid index");
    let budgets = [
        (CpSolveBudget::Unbounded, SolveBudgetScope::WholeRequest),
        (
            CpSolveBudget::AssignmentLimit(NonZeroU64::MIN),
            SolveBudgetScope::WholeRequest,
        ),
        (
            CpSolveBudget::search_cycle_limit(NonZeroU64::MIN),
            SolveBudgetScope::PerSubsolve,
        ),
        (
            CpSolveBudget::TimeLimit(std::time::Duration::from_millis(1)),
            SolveBudgetScope::WholeRequest,
        ),
    ];
    for (budget, expected) in budgets {
        let context = context(&index, budget, NonZeroUsize::MIN);
        assert!(
            context
                .terminated(
                    constraint_solver_model::CandidateSelectionSearchTermination::FrontierExhausted,
                    None,
                    CandidateSelectionSearchWork::default(),
                )
                .into_evidence()
                .contains(&BackendEvidence::SolveBudgetScope { scope: expected })
        );
    }
}

#[test]
fn invalid_outcome_maps_fail_closed_with_typed_report_evidence() {
    let problem = CandidateSelectionProblem::new("invalid-outcome");
    let index = CandidateSelectionIndex::new(&problem).expect("valid index");
    let context = context(&index, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let report = from_search(
        &context,
        SearchOutcome::from_parts(
            SearchTerminal::GoalSatisfied,
            Vec::new(),
            0,
            CandidateSelectionSearchWork::default(),
            RetainedDenseContradiction::Absent,
            crate::learning::DenseLearnedNogoodStatistics::default(),
        ),
    )
    .into_pool_report();
    assert_eq!(report.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(report.returned_count(), 0);
    assert_eq!(report.solutions(), []);
    assert!(report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionBackendFailureCause {
            phase: CandidateSelectionBackendFailurePhase::Report,
            cause:
                constraint_solver_model::CandidateSelectionSearchCause::OutcomeProjection(
                    constraint_solver_model::CandidateSelectionOutcomeProjectionCause::GoalCardinality {
                        retained: 0
                    }
                ),
            ..
        }
    )));
}

/// A canonical non-domain instance: a three-vertex clique with two colours,
/// the smallest pigeonhole that forces a real empty-domain prune.
fn pigeonhole_unsat() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("pigeonhole-unsat");
    for vertex in 0..3_usize {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("v{vertex}"),
            (0..2_usize)
                .map(|color| CandidateSelectionCandidate::new(format!("c{color}")))
                .collect(),
        ));
    }
    for left in 0..3_usize {
        for right in (left + 1)..3_usize {
            for color in 0..2_usize {
                problem = problem.with_conflict(CandidateConflict::new(
                    CandidateRef::new(format!("v{left}"), format!("c{color}")),
                    CandidateRef::new(format!("v{right}"), format!("c{color}")),
                ));
            }
        }
    }
    problem
}

/// Runs a real engine solve and returns its prepared graph and work counters.
///
/// The counters must come from a solve rather than from a builder: a
/// hand-written `empty_domain_prunes` proves the projection reads the field,
/// not that a solve can ever put a non-zero value there.
fn solved_work(
    problem: &CandidateSelectionProblem,
) -> (
    crate::preparation::PreparedConflictGraph,
    CandidateSelectionSearchWork,
) {
    let index = CandidateSelectionIndex::new(problem).expect("valid index");
    let prepared = crate::preparation::PreparedConflictGraph::prepare(index).expect("prepared");
    let (PrepareOutcome::Ready(graph) | PrepareOutcome::Infeasible(graph)) = prepared;
    let outcome = crate::engine::solve(
        &graph,
        crate::engine::SearchOptions::new(
            crate::engine::AdmittedBudget::Unbounded,
            NonZeroUsize::MIN,
            InferencePolicy::SingletonClosure,
            LearnedNogoodPolicy::DEFAULT,
            constraint_solver_model::CandidateSelectionContradictionRetention::default(),
            constraint_solver_model::CandidateSelectionPoolPolicy::default(),
        ),
    );
    let (_terminal, _solutions, _observed, work, _retained) = outcome.into_parts();
    (graph, work)
}

/// A report-phase failure still carries the traversal's counters, so it must
/// not claim nothing was observed when the counters say a domain emptied.
///
/// This is the one path on which `Absent(InferenceNotRetained)` is reachable:
/// the engine seals the first contradiction of every healthy solve, but a
/// projection failure publishes work without a projected chain. The counters
/// here come from an actual contradictory solve of a canonical pigeonhole, so
/// the law is about a state a search really reaches rather than about a number
/// typed into a builder.
#[test]
fn failed_report_names_an_observed_contradiction_it_did_not_retain() {
    let problem = pigeonhole_unsat();
    let (graph, observed) = solved_work(&problem);
    assert!(
        observed.empty_domain_prunes > 0,
        "the canonical pigeonhole must empty a domain, or this law proves nothing"
    );
    let context = context(&graph.index, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let report = from_search(
        &context,
        SearchOutcome::from_parts(
            SearchTerminal::GoalSatisfied,
            Vec::new(),
            0,
            observed,
            RetainedDenseContradiction::Absent,
            crate::learning::DenseLearnedNogoodStatistics::default(),
        ),
    )
    .into_pool_report();
    assert_eq!(
        retained_disposition(&report),
        constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(
            constraint_solver_model::CandidateSelectionContradictionAbsence::InferenceNotRetained,
        )
    );
}

/// Negative control for the law above: with no prune, the same failing path
/// still reports `NotObserved`, so the reason is the state's doing rather than
/// a constant swapped for the previous one.
#[test]
fn failed_report_without_a_prune_still_reports_nothing_observed() {
    let problem = pigeonhole_sat();
    let (graph, observed) = solved_work(&problem);
    assert_eq!(
        observed.empty_domain_prunes, 0,
        "the two-vertex two-colour instance must not empty a domain"
    );
    let context = context(&graph.index, CpSolveBudget::Unbounded, NonZeroUsize::MIN);
    let report = from_search(
        &context,
        SearchOutcome::from_parts(
            SearchTerminal::GoalSatisfied,
            Vec::new(),
            0,
            observed,
            RetainedDenseContradiction::Absent,
            crate::learning::DenseLearnedNogoodStatistics::default(),
        ),
    )
    .into_pool_report();
    assert_eq!(
        retained_disposition(&report),
        constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(
            constraint_solver_model::CandidateSelectionContradictionAbsence::NotObserved,
        )
    );
}

/// The same shape as [`pigeonhole_unsat`] with one edge fewer, so it is
/// satisfiable and its solve empties no domain.
fn pigeonhole_sat() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("pigeonhole-sat");
    for vertex in 0..2_usize {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("v{vertex}"),
            (0..2_usize)
                .map(|color| CandidateSelectionCandidate::new(format!("c{color}")))
                .collect(),
        ));
    }
    for color in 0..2_usize {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("v0", format!("c{color}")),
            CandidateRef::new("v1", format!("c{color}")),
        ));
    }
    problem
}

fn retained_disposition(
    report: &constraint_solver_model::CandidateSelectionPoolReport,
) -> constraint_solver_model::CandidateSelectionRetainedContradiction {
    report
        .evidence()
        .iter()
        .find_map(BackendEvidence::candidate_selection_retained_contradiction)
        .expect("a terminated report publishes a retention disposition")
        .clone()
}
