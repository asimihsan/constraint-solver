// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive projection from one traversal terminal into public reports.

#![allow(
    clippy::redundant_pub_crate,
    reason = "report projection is shared only by the backend facade"
)]

use std::num::NonZeroUsize;

use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
use constraint_solver_model::{
    BackendEvidence, CandidateSelectionBackendFailurePhase, CandidateSelectionCommonEvidence,
    CandidateSelectionContradiction, CandidateSelectionLogicalTransition,
    CandidateSelectionOutcome, CandidateSelectionPoolRequest, CandidateSelectionResidualEvidence,
    CandidateSelectionSearchTermination, CandidateSelectionSolution,
    CandidateSelectionSolutionRetention, CandidateSelectionTerminalCause, CpSolveBudget,
    RetainedChain,
};

use crate::{
    capability::BACKEND_SLOT,
    engine::{RetainedDenseContradiction, SearchFailure, SearchOutcome, SearchTerminal},
    state::DenseLogicalTransition,
};

mod failure;
mod preparation;
mod status;
#[cfg(feature = "search-study")]
pub(crate) use failure::evidence as study_failure_evidence;
pub(crate) use preparation::preparation_error_pool;
#[cfg(test)]
pub(crate) use preparation::preparation_failure;
use status::{SearchReportStatus, search_termination, terminal_status};

#[cfg(feature = "search-study")]
pub(crate) fn study_search_termination(
    terminal: SearchTerminal,
) -> CandidateSelectionSearchTermination {
    search_termination(terminal)
}

/// Immutable report inputs shared by every terminal projection.
#[derive(Clone, Copy, Debug, bon::Builder)]
pub(crate) struct ReportContext<'index> {
    index: &'index CandidateSelectionIndex,
    budget: CpSolveBudget,
    pool: CandidateSelectionPoolRequest,
}

impl ReportContext<'_> {
    pub(crate) const fn index(&self) -> &CandidateSelectionIndex {
        self.index
    }

    pub(crate) const fn requested(&self) -> std::num::NonZeroUsize {
        self.pool.capacity()
    }

    pub(crate) fn not_started(&self) -> CandidateSelectionCommonEvidence {
        CandidateSelectionCommonEvidence::not_started()
            .backend(BACKEND_SLOT)
            .problem_shape(self.index.problem_shape())
            .pool_request(self.pool)
            .budget(self.budget)
            .call()
    }

    pub(crate) fn backend_failed_before_search(&self) -> CandidateSelectionCommonEvidence {
        CandidateSelectionCommonEvidence::backend_failed_before_search()
            .backend(BACKEND_SLOT)
            .problem_shape(self.index.problem_shape())
            .pool_request(self.pool)
            .budget(self.budget)
            .call()
    }

    pub(crate) fn terminated(
        &self,
        termination: CandidateSelectionSearchTermination,
        retained_chain: Option<RetainedChain>,
        work: constraint_solver_model::CandidateSelectionSearchWork,
    ) -> CandidateSelectionCommonEvidence {
        CandidateSelectionCommonEvidence::terminated_with_work()
            .backend(BACKEND_SLOT)
            .problem_shape(self.index.problem_shape())
            .pool_request(self.pool)
            .budget(self.budget)
            .termination(termination)
            .maybe_retained_chain(retained_chain)
            .work(work)
            .call()
    }
}

pub(crate) fn unsupported_with_cause(
    context: &ReportContext<'_>,
    _reason: impl Into<String>,
    cause: CandidateSelectionTerminalCause,
) -> CandidateSelectionOutcome {
    let common = context.not_started();
    CandidateSelectionOutcome::unsupported_from_common()
        .problem(context.index.problem().name.as_str())
        .common(common)
        .cause(cause)
        .call()
}

/// Projects a capability rejection after indexing, retaining the common
/// budget/shape/work contract and a typed terminal cause.
pub(crate) fn unsupported_indexed(
    context: &ReportContext<'_>,
    reason: impl Into<String>,
    cause: CandidateSelectionTerminalCause,
) -> CandidateSelectionOutcome {
    unsupported_with_cause(context, reason, cause)
}

pub(crate) fn from_search(
    context: &ReportContext<'_>,
    search_outcome: SearchOutcome,
) -> CandidateSelectionOutcome {
    let index = context.index();
    let requested = context.requested();
    let (terminal, selected_solutions, observed_solutions, work, retained) =
        search_outcome.into_parts();
    let mut residual_evidence = Vec::new();
    if let SearchTerminal::Failed(failure) = &terminal {
        residual_evidence.push(failure::evidence(
            CandidateSelectionBackendFailurePhase::Search,
            failure.clone(),
        ));
    }
    let status = match terminal_status(&terminal, selected_solutions.len(), requested) {
        Ok(projection) => projection,
        Err(invariant) => {
            let failure = SearchFailure::OutcomeProjection(invariant);
            residual_evidence.push(failure::evidence(
                CandidateSelectionBackendFailurePhase::Report,
                failure,
            ));
            return failed_report(context, work, residual_evidence);
        }
    };

    let mut solutions = Vec::with_capacity(selected_solutions.len());
    for (rank_index, selected) in selected_solutions.into_iter().enumerate() {
        let rank = match u64::try_from(rank_index) {
            Ok(rank) => rank,
            Err(_error) => {
                return rank_overflow_report(
                    context,
                    rank_index,
                    terminal,
                    retained,
                    work,
                    residual_evidence,
                );
            }
        };
        let evaluation = selected.into_parts();
        let (assignment, score) = match index.materialize_evaluated_selection(&evaluation) {
            Ok(score) => score,
            Err(error) => {
                let failure = SearchFailure::ScoreValidation(error.validation_cause().clone());
                residual_evidence.push(failure::evidence(
                    CandidateSelectionBackendFailurePhase::Report,
                    failure,
                ));
                return failed_report(context, work, residual_evidence);
            }
        };
        solutions.push(CandidateSelectionSolution {
            assignment,
            score,
            rank,
        });
    }
    let backend_failed = matches!(terminal, SearchTerminal::Failed(_));
    let termination = search_termination(terminal);
    let retained_witness = match retained_contradiction(index, retained) {
        Ok(retained_witness) => retained_witness,
        Err(failure) => {
            residual_evidence.push(failure::evidence(
                CandidateSelectionBackendFailurePhase::Report,
                failure,
            ));
            return failed_report(context, work, residual_evidence);
        }
    };
    let completed_common = context.terminated(termination, retained_witness, work);
    let common = if backend_failed {
        completed_common.into_backend_failed()
    } else {
        completed_common
    };
    OutcomeProjection::builder()
        .status(status)
        .problem(index.problem().name.as_str())
        .common(common)
        .residual_evidence(CandidateSelectionResidualEvidence::from_events(
            residual_evidence,
        ))
        .requested(requested)
        .observed_solutions(observed_solutions)
        .solutions(solutions)
        .build()
        .into_outcome()
}

fn rank_overflow_report(
    context: &ReportContext<'_>,
    rank_index: usize,
    terminal: SearchTerminal,
    retained: RetainedDenseContradiction,
    work: constraint_solver_model::CandidateSelectionSearchWork,
    mut residual_evidence: Vec<BackendEvidence>,
) -> CandidateSelectionOutcome {
    let index = context.index();
    residual_evidence.push(BackendEvidence::CandidateSelectionTerminalCause {
        backend: BACKEND_SLOT,
        cause: CandidateSelectionTerminalCause::CandidateRankOutOfRange {
            operands: constraint_solver_model::PortableRankOverflowOperands::from_source_index(
                rank_index,
                0,
                u64::MAX,
            ),
        },
    });
    let retained_witness = match retained_contradiction(index, retained) {
        Ok(retained_witness) => retained_witness,
        Err(failure) => {
            residual_evidence.push(failure::evidence(
                CandidateSelectionBackendFailurePhase::Report,
                failure,
            ));
            return failed_report(context, work, residual_evidence);
        }
    };
    let completed_common = context.terminated(search_termination(terminal), retained_witness, work);
    CandidateSelectionOutcome::unknown_without_solution_from_common()
        .problem(index.problem().name.as_str())
        .common(completed_common.into_backend_failed())
        .residual_evidence(CandidateSelectionResidualEvidence::from_events(
            residual_evidence,
        ))
        .call()
}

#[derive(bon::Builder)]
struct OutcomeProjection<'problem> {
    status: SearchReportStatus,
    problem: &'problem str,
    common: CandidateSelectionCommonEvidence,
    residual_evidence: CandidateSelectionResidualEvidence,
    requested: NonZeroUsize,
    observed_solutions: usize,
    solutions: Vec<CandidateSelectionSolution>,
}

impl OutcomeProjection<'_> {
    fn into_outcome(self) -> CandidateSelectionOutcome {
        let Self {
            status,
            problem,
            common,
            residual_evidence,
            requested,
            observed_solutions,
            solutions: raw_solutions,
        } = self;
        let retained = raw_solutions.len();
        let solution_retention = CandidateSelectionSolutionRetention::from(raw_solutions);
        match (status, solution_retention) {
            (
                SearchReportStatus::Optimal,
                CandidateSelectionSolutionRetention::NonEmpty(retained_solutions),
            ) => CandidateSelectionOutcome::optimal_from_common()
                .problem(problem)
                .common(common)
                .residual_evidence(residual_evidence)
                .observed_solutions(observed_solutions)
                .solutions(retained_solutions)
                .call(),
            (
                SearchReportStatus::Feasible,
                CandidateSelectionSolutionRetention::NonEmpty(retained_solutions),
            ) => CandidateSelectionOutcome::feasible_from_common()
                .problem(problem)
                .common(common)
                .residual_evidence(residual_evidence)
                .observed_solutions(observed_solutions)
                .solutions(retained_solutions)
                .call(),
            (SearchReportStatus::Infeasible, CandidateSelectionSolutionRetention::None) => {
                CandidateSelectionOutcome::infeasible_from_common()
                    .problem(problem)
                    .common(common)
                    .residual_evidence(residual_evidence)
                    .call()
            }
            (
                SearchReportStatus::Unknown,
                CandidateSelectionSolutionRetention::NonEmpty(retained_solutions),
            ) => CandidateSelectionOutcome::unknown_from_common_with_observed()
                .problem(problem)
                .common(common)
                .residual_evidence(residual_evidence)
                .observed_solutions(observed_solutions)
                .solutions(retained_solutions)
                .call(),
            (SearchReportStatus::Unknown, CandidateSelectionSolutionRetention::None) => {
                CandidateSelectionOutcome::unknown_without_solution_from_common()
                    .problem(problem)
                    .common(common)
                    .residual_evidence(residual_evidence)
                    .call()
            }
            (
                SearchReportStatus::Optimal | SearchReportStatus::Feasible,
                CandidateSelectionSolutionRetention::None,
            )
            | (SearchReportStatus::Infeasible, CandidateSelectionSolutionRetention::NonEmpty(_)) => {
                let backend = common.backend();
                let cause = CandidateSelectionTerminalCause::InternalFailure {
                    requested: requested.get(),
                    retained,
                    observed: observed_solutions,
                };
                CandidateSelectionOutcome::unknown_without_solution_from_common()
                    .problem(problem)
                    .common(common.into_backend_failed())
                    .residual_evidence(residual_evidence.with_event(
                        BackendEvidence::CandidateSelectionTerminalCause { backend, cause },
                    ))
                    .call()
            }
        }
    }
}

/// Projects the engine's sealed chain, if one was retained.
///
/// Returning [`None`] states only that no chain is held. Why it is absent is
/// not decided here: the report envelope derives that from the traversal's own
/// counters, so this projection cannot claim nothing was observed.
fn retained_contradiction(
    index: &CandidateSelectionIndex,
    retained: RetainedDenseContradiction,
) -> Result<Option<RetainedChain>, SearchFailure> {
    let RetainedDenseContradiction::Replayable {
        retention,
        chain: dense,
    } = retained
    else {
        return Ok(None);
    };
    let Some(item) = index.item_key_at(dense.contradicted_item) else {
        return Err(SearchFailure::InvariantViolation(
            crate::engine::SearchInvariant::MissingSingleton {
                item: dense.contradicted_item,
            },
        ));
    };
    let first_transition = public_transition(index, dense.first_transition)?;
    let remaining_transitions = dense
        .remaining_transitions
        .into_iter()
        .map(|transition| public_transition(index, transition))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(RetainedChain {
        retention,
        chain: Box::new(
            CandidateSelectionContradiction::builder()
                .inventory(index.problem().clone())
                .contradicted_item(index.item_id(item).clone())
                .first_transition(first_transition)
                .remaining_transitions(remaining_transitions)
                .build(),
        ),
    }))
}

fn public_transition(
    index: &CandidateSelectionIndex,
    transition: DenseLogicalTransition,
) -> Result<CandidateSelectionLogicalTransition, SearchFailure> {
    match transition {
        DenseLogicalTransition::Decision { selected } => {
            Ok(CandidateSelectionLogicalTransition::Decision {
                selected: public_candidate(index, selected)?,
            })
        }
        DenseLogicalTransition::ExactOneElimination { selected, removed } => {
            Ok(CandidateSelectionLogicalTransition::ExactOneElimination {
                selected: public_candidate(index, selected)?,
                removed: public_candidate(index, removed)?,
            })
        }
        DenseLogicalTransition::PairConflictElimination { selected, removed } => Ok(
            CandidateSelectionLogicalTransition::PairConflictElimination {
                selected: public_candidate(index, selected)?,
                removed: public_candidate(index, removed)?,
            },
        ),
        DenseLogicalTransition::NoSupportElimination {
            removed,
            support_item,
        } => Ok(CandidateSelectionLogicalTransition::NoSupportElimination {
            removed: public_candidate(index, removed)?,
            support_item: index.item_id(support_item).clone(),
        }),
    }
}

fn public_candidate(
    index: &CandidateSelectionIndex,
    candidate: constraint_solver_model::candidate_selection::backend_index::CandidateKey,
) -> Result<constraint_solver_model::CandidateRef, SearchFailure> {
    index.try_candidate_ref(candidate).ok_or_else(|| {
        SearchFailure::InvariantViolation(crate::engine::SearchInvariant::MissingCandidate {
            item: candidate.item().index(),
            ordinal: candidate.index(),
        })
    })
}

fn failed_report(
    context: &ReportContext<'_>,
    work: constraint_solver_model::CandidateSelectionSearchWork,
    residual_evidence: Vec<BackendEvidence>,
) -> CandidateSelectionOutcome {
    let index = context.index();
    let common = context
        .terminated(
            CandidateSelectionSearchTermination::FrontierExhausted,
            None,
            work,
        )
        .into_backend_failed();
    CandidateSelectionOutcome::unknown_without_solution_from_common()
        .problem(index.problem().name.as_str())
        .common(common)
        .residual_evidence(CandidateSelectionResidualEvidence::from_events(
            residual_evidence,
        ))
        .call()
}

#[cfg(test)]
#[path = "report_contract_tests.rs"]
mod report_contract_tests;
#[cfg(test)]
#[path = "report/status_tests.rs"]
mod status_tests;
