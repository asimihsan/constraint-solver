// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Projects a finalized Pumpkin pool into the shared outcome.

use constraint_solver_core::{
    BackendEvidence, CandidateSelectionOutcome, CandidateSelectionResidualEvidence,
    CandidateSelectionSolution, CandidateSelectionSolutionRetention, CandidateSelectionStatus,
    CandidateSelectionTerminalCause,
};

#[derive(bon::Builder)]
pub(super) struct PoolOutcomeProjection<'problem> {
    status: CandidateSelectionStatus,
    problem: &'problem str,
    common: constraint_solver_core::CandidateSelectionCommonEvidence,
    residual_evidence: CandidateSelectionResidualEvidence,
    observed_solutions: usize,
    solutions: Vec<CandidateSelectionSolution>,
    metrics: constraint_solver_core::CandidateSelectionPoolPhaseMetrics,
}

impl PoolOutcomeProjection<'_> {
    pub(super) fn into_outcome(self) -> CandidateSelectionOutcome {
        let Self {
            status,
            problem,
            common,
            residual_evidence,
            observed_solutions,
            solutions: raw_solutions,
            metrics,
        } = self;
        let retained = raw_solutions.len();
        match (
            status,
            CandidateSelectionSolutionRetention::from(raw_solutions),
        ) {
            (
                CandidateSelectionStatus::Optimal,
                CandidateSelectionSolutionRetention::NonEmpty(retained_solutions),
            ) => CandidateSelectionOutcome::optimal_from_common()
                .problem(problem)
                .common(common)
                .residual_evidence(residual_evidence)
                .observed_solutions(observed_solutions)
                .solutions(retained_solutions)
                .pool_metrics(metrics)
                .call(),
            (
                CandidateSelectionStatus::Feasible,
                CandidateSelectionSolutionRetention::NonEmpty(retained_solutions),
            ) => CandidateSelectionOutcome::feasible_from_common()
                .problem(problem)
                .common(common)
                .residual_evidence(residual_evidence)
                .observed_solutions(observed_solutions)
                .solutions(retained_solutions)
                .pool_metrics(metrics)
                .call(),
            (CandidateSelectionStatus::Infeasible, CandidateSelectionSolutionRetention::None) => {
                CandidateSelectionOutcome::infeasible_from_common()
                    .problem(problem)
                    .common(common)
                    .residual_evidence(residual_evidence)
                    .call()
            }
            (
                CandidateSelectionStatus::Unknown,
                CandidateSelectionSolutionRetention::NonEmpty(retained_solutions),
            ) => CandidateSelectionOutcome::unknown_from_common_with_observed()
                .problem(problem)
                .common(common)
                .residual_evidence(residual_evidence)
                .observed_solutions(observed_solutions)
                .solutions(retained_solutions)
                .pool_metrics(metrics)
                .call(),
            (CandidateSelectionStatus::Unknown, CandidateSelectionSolutionRetention::None) => {
                CandidateSelectionOutcome::unknown_without_solution_from_common()
                    .problem(problem)
                    .common(common)
                    .residual_evidence(residual_evidence)
                    .call()
            }
            (
                CandidateSelectionStatus::Unsupported { reason: _reason },
                CandidateSelectionSolutionRetention::None,
            ) => unsupported_pool_outcome(
                problem,
                common,
                residual_evidence,
                retained,
                observed_solutions,
            ),
            (
                CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Feasible,
                CandidateSelectionSolutionRetention::None,
            )
            | (
                CandidateSelectionStatus::Infeasible | CandidateSelectionStatus::Unsupported { .. },
                CandidateSelectionSolutionRetention::NonEmpty(_),
            ) => PoolProjectionFailure::builder()
                .problem(problem)
                .common(common)
                .residual_evidence(residual_evidence)
                .retained(retained)
                .observed(observed_solutions)
                .build()
                .into_outcome(),
        }
    }
}

fn unsupported_pool_outcome(
    problem: &str,
    common: constraint_solver_core::CandidateSelectionCommonEvidence,
    residual_evidence: CandidateSelectionResidualEvidence,
    retained: usize,
    observed: usize,
) -> CandidateSelectionOutcome {
    match residual_evidence.split_terminal_cause(common.backend()) {
        Ok((cause, additional_evidence)) => CandidateSelectionOutcome::unsupported_from_common()
            .problem(problem)
            .common(common)
            .additional_evidence(additional_evidence)
            .cause(cause)
            .call(),
        Err(_cause_error) => PoolProjectionFailure::builder()
            .problem(problem)
            .common(common)
            .residual_evidence(CandidateSelectionResidualEvidence::none())
            .retained(retained)
            .observed(observed)
            .build()
            .into_outcome(),
    }
}

#[derive(bon::Builder)]
struct PoolProjectionFailure<'problem> {
    problem: &'problem str,
    common: constraint_solver_core::CandidateSelectionCommonEvidence,
    residual_evidence: CandidateSelectionResidualEvidence,
    retained: usize,
    observed: usize,
}

impl PoolProjectionFailure<'_> {
    fn into_outcome(self) -> CandidateSelectionOutcome {
        let backend = self.common.backend();
        let cause = CandidateSelectionTerminalCause::InternalFailure {
            requested: self.common.pool_request().capacity().get(),
            retained: self.retained,
            observed: self.observed,
        };
        CandidateSelectionOutcome::unknown_without_solution_from_common()
            .problem(self.problem)
            .common(self.common.into_backend_failed())
            .residual_evidence(
                self.residual_evidence.with_event(
                    BackendEvidence::CandidateSelectionTerminalCause { backend, cause },
                ),
            )
            .call()
    }
}
