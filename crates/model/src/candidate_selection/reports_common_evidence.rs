// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exact-once decoding of the candidate-selection common evidence envelope.

use super::super::common_evidence::{
    CandidateSelectionCommonEvidenceParts, CandidateSelectionCommonEvidenceValidationError,
};
use super::validation::OutcomeValidationError;
use crate::{
    BackendEvidence, BackendSlot, CandidateSelectionAssignmentsDisposition,
    CandidateSelectionCommonEvidence, CandidateSelectionPoolRequest,
    CandidateSelectionProblemShape, CandidateSelectionResidualEvidence,
    CandidateSelectionRetainedContradiction, CandidateSelectionSearchWorkDisposition,
    CandidateSelectionTerminationDisposition, CpSolveBudget, SolveBudgetScope,
    backend_evidence::CandidateSelectionCommonEvidenceField,
};

pub(super) struct ParsedEvidence {
    common: CandidateSelectionCommonEvidence,
    residual_evidence: CandidateSelectionResidualEvidence,
}

impl ParsedEvidence {
    pub(super) fn into_parts(
        self,
    ) -> (
        CandidateSelectionCommonEvidence,
        CandidateSelectionResidualEvidence,
    ) {
        (self.common, self.residual_evidence)
    }
}

#[derive(Default)]
enum EvidenceSlot<T> {
    #[default]
    Missing,
    Present(T),
}

impl<T> EvidenceSlot<T> {
    fn record(&mut self, value: T) -> Result<(), OutcomeValidationError> {
        if matches!(self, Self::Present(_)) {
            return Err(OutcomeValidationError::DuplicateEvidence);
        }
        *self = Self::Present(value);
        Ok(())
    }

    fn require(self) -> Result<T, OutcomeValidationError> {
        match self {
            Self::Missing => Err(OutcomeValidationError::MissingCommonEvidence),
            Self::Present(value) => Ok(value),
        }
    }
}

#[derive(Default)]
struct CommonEvidenceAccumulator {
    budget: EvidenceSlot<CpSolveBudget>,
    scope: EvidenceSlot<SolveBudgetScope>,
    shape: EvidenceSlot<CandidateSelectionProblemShape>,
    pool_request: EvidenceSlot<CandidateSelectionPoolRequest>,
    termination: EvidenceSlot<CandidateSelectionTerminationDisposition>,
    retained_contradiction: EvidenceSlot<CandidateSelectionRetainedContradiction>,
    work: EvidenceSlot<CandidateSelectionSearchWorkDisposition>,
    assignments: EvidenceSlot<CandidateSelectionAssignmentsDisposition>,
}

impl CommonEvidenceAccumulator {
    fn observe(
        &mut self,
        expected_backend: BackendSlot,
        field: CandidateSelectionCommonEvidenceField<'_>,
    ) -> Result<(), OutcomeValidationError> {
        match field {
            CandidateSelectionCommonEvidenceField::Budget(value) => self.budget.record(value),
            CandidateSelectionCommonEvidenceField::BudgetScope(value) => self.scope.record(value),
            CandidateSelectionCommonEvidenceField::Assignments {
                backend,
                disposition,
            } => {
                validate_backend(expected_backend, backend)?;
                self.assignments.record(disposition)
            }
            CandidateSelectionCommonEvidenceField::ProblemShape { backend, shape } => {
                validate_backend(expected_backend, backend)?;
                self.shape.record(shape.clone())
            }
            CandidateSelectionCommonEvidenceField::PoolRequest { backend, request } => {
                validate_backend(expected_backend, backend)?;
                self.pool_request.record(request)
            }
            CandidateSelectionCommonEvidenceField::Termination {
                backend,
                disposition,
            } => {
                validate_backend(expected_backend, backend)?;
                self.termination.record(disposition.clone())
            }
            CandidateSelectionCommonEvidenceField::RetainedContradiction { backend, retained } => {
                validate_backend(expected_backend, backend)?;
                self.retained_contradiction.record(retained.clone())
            }
            CandidateSelectionCommonEvidenceField::SearchWork {
                backend,
                disposition,
            } => {
                validate_backend(expected_backend, backend)?;
                self.work.record(*disposition)
            }
        }
    }

    fn finish(
        self,
        backend: BackendSlot,
    ) -> Result<CandidateSelectionCommonEvidence, OutcomeValidationError> {
        let budget = self.budget.require()?;
        let scope = self.scope.require()?;
        let shape = self.shape.require()?;
        let pool_request = self.pool_request.require()?;
        let termination = self.termination.require()?;
        let retained_contradiction = self.retained_contradiction.require()?;
        let search_work = self.work.require()?;
        let assignments = self.assignments.require()?;

        if scope != budget.scope() {
            return Err(OutcomeValidationError::MismatchedEvidence);
        }
        CandidateSelectionCommonEvidence::try_from(
            CandidateSelectionCommonEvidenceParts::builder()
                .backend(backend)
                .problem_shape(shape)
                .pool_request(pool_request)
                .budget(budget)
                .termination(termination)
                .retained_contradiction(retained_contradiction)
                .search_work(search_work)
                .assignments(assignments)
                .build(),
        )
        .map_err(|error| match error {
            CandidateSelectionCommonEvidenceValidationError::Lifecycle => {
                OutcomeValidationError::MismatchedEvidence
            }
            CandidateSelectionCommonEvidenceValidationError::AssignmentsAgainstWork {
                completed,
                reported,
            } => OutcomeValidationError::AssignmentsAgainstWork {
                completed,
                reported,
            },
        })
    }
}

pub(super) fn parse_common_evidence(
    backend: BackendSlot,
    evidence: Vec<BackendEvidence>,
) -> Result<ParsedEvidence, OutcomeValidationError> {
    let mut accumulator = CommonEvidenceAccumulator::default();
    for item in &evidence {
        if let Some(field) = item.candidate_selection_common_field() {
            accumulator.observe(backend, field)?;
        }
    }
    let common = accumulator.finish(backend)?;
    let residual_evidence = CandidateSelectionResidualEvidence::from_events(
        evidence
            .into_iter()
            .filter(|item| item.candidate_selection_common_field().is_none())
            .collect(),
    );
    Ok(ParsedEvidence {
        common,
        residual_evidence,
    })
}

fn validate_backend(
    expected: BackendSlot,
    observed: BackendSlot,
) -> Result<(), OutcomeValidationError> {
    if expected == observed {
        Ok(())
    } else {
        Err(OutcomeValidationError::MismatchedEvidence)
    }
}
