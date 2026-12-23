// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::super::validation::{OutcomeValidationError, TerminalPayload, TerminalPayloadDraft};
use super::super::{
    CandidateSelectionOutcome, CandidateSelectionPoolPhaseMetrics, CandidateSelectionPoolStatus,
    CandidateSelectionSolution,
};
use crate::{
    BackendEvidence, CandidateSelectionCommonEvidence, CandidateSelectionNonEmptySolutions,
    CandidateSelectionResidualEvidence, CandidateSelectionStatus, CandidateSelectionTerminalCause,
};

#[derive(bon::Builder)]
struct OutcomeAssembly {
    problem: String,
    common: CandidateSelectionCommonEvidence,
    residual_evidence: CandidateSelectionResidualEvidence,
    status: CandidateSelectionStatus,
    observed_solutions: usize,
    solutions: OutcomeSolutions,
    pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
}

#[derive(Clone)]
enum OutcomeSolutions {
    None,
    Retained(CandidateSelectionNonEmptySolutions),
}

impl OutcomeSolutions {
    fn into_wire(self) -> Vec<CandidateSelectionSolution> {
        match self {
            Self::None => Vec::new(),
            Self::Retained(solutions) => solutions.into_vec(),
        }
    }
}

impl From<OutcomeAssembly> for CandidateSelectionOutcome {
    fn from(assembly: OutcomeAssembly) -> Self {
        match assembly.terminal_payload() {
            Ok(payload) => payload.into(),
            Err(cause) => assembly.into_construction_failure(cause),
        }
    }
}

impl OutcomeAssembly {
    fn pool_status(&self) -> CandidateSelectionPoolStatus {
        super::pool_status_for(
            self.status.family(),
            self.common.pool_request().capacity().get(),
            self.observed_solutions,
        )
    }

    fn terminal_payload(&self) -> Result<TerminalPayload, OutcomeValidationError> {
        let backend = self.common.backend();
        let assignments_visited = match self.common.assignments() {
            crate::CandidateSelectionAssignmentsDisposition::Available(count) => Some(count),
            crate::CandidateSelectionAssignmentsDisposition::Unavailable => None,
        };
        let mut evidence = self.common.clone().into_evidence();
        evidence.extend(self.residual_evidence.clone().into_events());
        TerminalPayloadDraft::builder()
            .problem(self.problem.clone())
            .backend(backend)
            .status(self.status.clone())
            .pool_status(self.pool_status())
            .requested_count(self.common.pool_request().capacity().get())
            .observed_solutions(self.observed_solutions)
            .deduplicated_count(0)
            .maybe_assignments_visited(assignments_visited)
            .solutions(self.solutions.clone().into_wire())
            .evidence(evidence)
            .maybe_pool_metrics(self.pool_metrics.clone())
            .build()
            .try_into()
    }

    fn into_construction_failure(self, cause: OutcomeValidationError) -> CandidateSelectionOutcome {
        let backend = self.common.backend();
        let requested_count = self.common.pool_request().capacity().get();
        let common = self.common.into_backend_failed();
        let assignments_visited = match common.assignments() {
            crate::CandidateSelectionAssignmentsDisposition::Available(count) => Some(count),
            crate::CandidateSelectionAssignmentsDisposition::Unavailable => None,
        };
        CandidateSelectionOutcome {
            problem: self.problem,
            common,
            residual_evidence: CandidateSelectionResidualEvidence::one(
                BackendEvidence::CandidateSelectionTerminalCause {
                    backend,
                    cause: CandidateSelectionTerminalCause::OutcomeConstruction { cause },
                },
            ),
            status: CandidateSelectionStatus::Unknown,
            pool_status: if requested_count == 1 {
                CandidateSelectionPoolStatus::SingleCandidate
            } else {
                CandidateSelectionPoolStatus::Truncated
            },
            requested_count,
            observed_solutions: 0,
            deduplicated_count: 0,
            assignments_visited,
            solutions: Vec::new(),
            pool_metrics: None,
        }
    }
}

#[bon::bon]
impl CandidateSelectionOutcome {
    #[builder]
    /// Builds an optimal terminal from typed common and residual evidence.
    pub fn optimal_from_common(
        #[builder(with = |problem: impl Into<String>| problem.into())] problem: String,
        common: CandidateSelectionCommonEvidence,
        residual_evidence: CandidateSelectionResidualEvidence,
        observed_solutions: usize,
        solutions: CandidateSelectionNonEmptySolutions,
        pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
    ) -> Self {
        OutcomeAssembly::builder()
            .problem(problem)
            .common(common)
            .residual_evidence(residual_evidence)
            .status(CandidateSelectionStatus::Optimal)
            .observed_solutions(observed_solutions)
            .solutions(OutcomeSolutions::Retained(solutions))
            .maybe_pool_metrics(pool_metrics)
            .build()
            .into()
    }

    #[builder]
    /// Builds a feasible truncated terminal from typed common and residual evidence.
    pub fn feasible_from_common(
        #[builder(with = |problem: impl Into<String>| problem.into())] problem: String,
        common: CandidateSelectionCommonEvidence,
        residual_evidence: CandidateSelectionResidualEvidence,
        observed_solutions: usize,
        solutions: CandidateSelectionNonEmptySolutions,
        pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
    ) -> Self {
        OutcomeAssembly::builder()
            .problem(problem)
            .common(common)
            .residual_evidence(residual_evidence)
            .status(CandidateSelectionStatus::Feasible)
            .observed_solutions(observed_solutions)
            .solutions(OutcomeSolutions::Retained(solutions))
            .maybe_pool_metrics(pool_metrics)
            .build()
            .into()
    }

    #[builder]
    /// Builds an infeasible terminal from typed common and residual evidence.
    pub fn infeasible_from_common(
        #[builder(with = |problem: impl Into<String>| problem.into())] problem: String,
        common: CandidateSelectionCommonEvidence,
        residual_evidence: CandidateSelectionResidualEvidence,
    ) -> Self {
        OutcomeAssembly::builder()
            .problem(problem)
            .common(common)
            .residual_evidence(residual_evidence)
            .status(CandidateSelectionStatus::Infeasible)
            .observed_solutions(0)
            .solutions(OutcomeSolutions::None)
            .build()
            .into()
    }

    #[builder]
    /// Builds an unknown terminal with an explicit observed-solution count.
    pub fn unknown_from_common_with_observed(
        #[builder(with = |problem: impl Into<String>| problem.into())] problem: String,
        common: CandidateSelectionCommonEvidence,
        residual_evidence: CandidateSelectionResidualEvidence,
        observed_solutions: usize,
        solutions: CandidateSelectionNonEmptySolutions,
        pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
    ) -> Self {
        OutcomeAssembly::builder()
            .problem(problem)
            .common(common)
            .residual_evidence(residual_evidence)
            .status(CandidateSelectionStatus::Unknown)
            .observed_solutions(observed_solutions)
            .solutions(OutcomeSolutions::Retained(solutions))
            .maybe_pool_metrics(pool_metrics)
            .build()
            .into()
    }

    #[builder]
    /// Builds an unsupported terminal from a typed not-started envelope.
    pub fn unsupported_from_common(
        #[builder(with = |problem: impl Into<String>| problem.into())] problem: String,
        common: CandidateSelectionCommonEvidence,
        #[builder(default = CandidateSelectionResidualEvidence::none())]
        additional_evidence: CandidateSelectionResidualEvidence,
        cause: CandidateSelectionTerminalCause,
    ) -> Self {
        let backend = common.backend();
        let reason = cause.to_string();
        OutcomeAssembly::builder()
            .problem(problem)
            .common(common)
            .residual_evidence(
                additional_evidence.with_event(BackendEvidence::CandidateSelectionTerminalCause {
                    backend,
                    cause,
                }),
            )
            .status(CandidateSelectionStatus::Unsupported { reason })
            .observed_solutions(0)
            .solutions(OutcomeSolutions::None)
            .build()
            .into()
    }

    #[builder]
    /// Builds an unknown terminal that observed and retained no solution.
    pub fn unknown_without_solution_from_common(
        #[builder(with = |problem: impl Into<String>| problem.into())] problem: String,
        common: CandidateSelectionCommonEvidence,
        residual_evidence: CandidateSelectionResidualEvidence,
    ) -> Self {
        OutcomeAssembly::builder()
            .problem(problem)
            .common(common)
            .residual_evidence(residual_evidence)
            .status(CandidateSelectionStatus::Unknown)
            .observed_solutions(0)
            .solutions(OutcomeSolutions::None)
            .build()
            .into()
    }

    /// Returns the typed stop before the outcome is projected into a report.
    #[must_use]
    pub const fn termination(&self) -> &crate::CandidateSelectionTerminationDisposition {
        self.common.termination()
    }

    /// Projects this terminal into the pool report view.
    #[must_use]
    pub fn into_pool_report(self) -> super::super::CandidateSelectionPoolReport {
        let backend = self.common.backend();
        let requested_count = self.common.pool_request().capacity().get();
        let mut evidence = self.common.into_evidence();
        evidence.extend(self.residual_evidence.into_events());
        super::super::CandidateSelectionPoolReport {
            problem: self.problem,
            backend,
            status: self.status,
            pool_status: self.pool_status,
            requested_count,
            returned_count: self.solutions.len(),
            observed_solutions: self.observed_solutions,
            deduplicated_count: self.deduplicated_count,
            assignments_visited: self.assignments_visited,
            solutions: self.solutions,
            evidence,
            pool_metrics: self.pool_metrics,
        }
    }

    /// Projects this terminal into the single-solution report view.
    #[must_use]
    pub fn into_report(self) -> super::super::CandidateSelectionReport {
        let backend = self.common.backend();
        let mut evidence = self.common.into_evidence();
        evidence.extend(self.residual_evidence.into_events());
        let first = self.solutions.into_iter().next();
        super::super::CandidateSelectionReport {
            problem: self.problem,
            backend,
            status: self.status,
            assignment: first.as_ref().map(|solution| solution.assignment.clone()),
            score: first.map(|solution| solution.score),
            assignments_visited: self.assignments_visited,
            evidence,
        }
    }
}
