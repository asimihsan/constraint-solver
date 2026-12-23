// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Live exact symbolic-domain proof execution with bounded replay cursors.

use constraint_solver_core::{
    EvaluationStatus,
    domain_enumeration::{
        RawSymbolicAssignment, RawSymbolicProofEvidence, RawSymbolicProofStreamEvidence,
        StreamingSymbolicDomainProofBackend, SymbolicDomainProofBackend, SymbolicProofBackendError,
        SymbolicProofCheckpoint, SymbolicProofRunDisposition, SymbolicProofStreamDigest,
        SymbolicProofStreamRunDisposition, ValidatedSymbolicCpRequest,
    },
};
use pumpkin_conflict_resolvers::resolvers::ResolutionResolver;
use pumpkin_core::{
    branching::{
        branchers::independent_variable_value_brancher::IndependentVariableValueBrancher,
        value_selection::InDomainMin, variable_selection::InputOrder,
    },
    results::solution_iterator::IteratedSolution,
    termination::Indefinite,
};

use crate::BACKEND_NAME;
use crate::exact_translate::{PumpkinModel, assignment_from_solution};
use crate::runtime::TranslationFailure;

/// Pumpkin adapter for exhaustive symbolic value and projected-domain proofs.
#[derive(Clone, Copy, Debug, Default)]
pub struct PumpkinSymbolicDomainProofBackend;

impl SymbolicDomainProofBackend for PumpkinSymbolicDomainProofBackend {
    fn backend_identity(&self) -> &'static str {
        BACKEND_NAME
    }

    fn run_symbolic_proof(
        &self,
        request: &ValidatedSymbolicCpRequest,
        checkpoint: Option<&SymbolicProofCheckpoint>,
        work_limit: u64,
    ) -> Result<SymbolicProofRunDisposition, SymbolicProofBackendError> {
        let mut assignments = Vec::new();
        match self.run_symbolic_proof_stream(
            request,
            checkpoint,
            work_limit,
            &mut |assignment| {
                assignments.push(assignment);
                Ok(())
            },
        )? {
            SymbolicProofStreamRunDisposition::Paused(resume_checkpoint) => {
                Ok(SymbolicProofRunDisposition::Paused(resume_checkpoint))
            }
            SymbolicProofStreamRunDisposition::Exhausted(_stream) => {
                let evidence = RawSymbolicProofEvidence::exhausted(
                    request,
                    self.backend_identity(),
                    request.checker_identity(),
                    assignments,
                )
                .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)?;
                Ok(SymbolicProofRunDisposition::Exhausted(evidence))
            }
        }
    }
}

impl StreamingSymbolicDomainProofBackend for PumpkinSymbolicDomainProofBackend {
    fn run_symbolic_proof_stream(
        &self,
        request: &ValidatedSymbolicCpRequest,
        checkpoint: Option<&SymbolicProofCheckpoint>,
        work_limit: u64,
        sink: &mut dyn FnMut(RawSymbolicAssignment) -> Result<(), SymbolicProofBackendError>,
    ) -> Result<SymbolicProofStreamRunDisposition, SymbolicProofBackendError> {
        if let Some(resume) = checkpoint {
            resume.validate_for(request, self.backend_identity())?;
        }
        let mut translated = match PumpkinModel::translate(request.model()) {
            Ok(translated) => translated,
            Err(TranslationFailure::Infeasible(_message)) => {
                return stream_evidence(request, SymbolicProofStreamDigest::new());
            }
            Err(error) => return Err(map_translation(error)),
        };
        let variables = translated.variables.clone();
        let encodings = translated.domain_encodings.clone();
        let branch_variables = variables.values().copied().collect::<Vec<_>>();
        let mut brancher =
            IndependentVariableValueBrancher::new(InputOrder::new(&branch_variables), InDomainMin);
        let mut termination = Indefinite;
        let mut resolver = ResolutionResolver::default();
        let mut iterator =
            translated
                .solver
                .get_solution_iterator(&mut brancher, &mut termination, &mut resolver);
        let prior_count = checkpoint.map_or(0, SymbolicProofCheckpoint::emitted_count);
        let expected_last = checkpoint.and_then(SymbolicProofCheckpoint::last_assignment);
        let mut prefix_digest = SymbolicProofStreamDigest::new();
        let mut stream_digest = SymbolicProofStreamDigest::new();
        let mut last_assignment = None;
        for _ordinal in 0..prior_count {
            let IteratedSolution::Solution(solution, _, _, _) = iterator.next_solution() else {
                return Err(SymbolicProofBackendError::CorruptCheckpoint);
            };
            let actual = raw_assignment(request, solution, &variables, &encodings)?;
            prefix_digest
                .push(&actual)
                .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)?;
            sink(actual.clone())?;
            stream_digest
                .push(&actual)
                .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)?;
            last_assignment = Some(actual);
        }
        if let Some(expected) = expected_last
            && last_assignment.as_ref() != Some(expected)
        {
            return Err(SymbolicProofBackendError::CorruptCheckpoint);
        }
        if let Some(resume_checkpoint) = checkpoint {
            let (_count, digest) = prefix_digest.clone().finish();
            if digest != *resume_checkpoint.prefix_digest() {
                return Err(SymbolicProofBackendError::CorruptCheckpoint);
            }
        }
        if work_limit == 0 {
            return pause(
                request,
                prior_count,
                last_assignment,
                prefix_digest,
                self.backend_identity(),
            );
        }
        let mut completed = 0_u64;
        loop {
            match iterator.next_solution() {
                IteratedSolution::Solution(solution, _, _, _) => {
                    let assignment = raw_assignment(request, solution, &variables, &encodings)?;
                    sink(assignment.clone())?;
                    stream_digest
                        .push(&assignment)
                        .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)?;
                    prefix_digest
                        .push(&assignment)
                        .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)?;
                    last_assignment = Some(assignment);
                    completed = completed
                        .checked_add(1)
                        .ok_or(SymbolicProofBackendError::InvalidEvidence)?;
                    if completed == work_limit {
                        return pause(
                            request,
                            prior_count
                                .checked_add(completed)
                                .ok_or(SymbolicProofBackendError::InvalidEvidence)?,
                            last_assignment,
                            prefix_digest,
                            self.backend_identity(),
                        );
                    }
                }
                IteratedSolution::Finished | IteratedSolution::Unsatisfiable => {
                    return stream_evidence(request, stream_digest);
                }
                IteratedSolution::Unknown => return Err(SymbolicProofBackendError::Unknown),
            }
        }
    }
}

fn stream_evidence(
    request: &ValidatedSymbolicCpRequest,
    digest: SymbolicProofStreamDigest,
) -> Result<SymbolicProofStreamRunDisposition, SymbolicProofBackendError> {
    let (assignment_count, evidence_digest) = digest.finish();
    RawSymbolicProofStreamEvidence::new(
        request,
        BACKEND_NAME,
        request.checker_identity(),
        constraint_solver_core::RawSymbolicProofStatus::Exhausted,
        assignment_count,
        evidence_digest,
    )
    .map(SymbolicProofStreamRunDisposition::Exhausted)
    .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)
}

fn raw_assignment(
    request: &ValidatedSymbolicCpRequest,
    solution: impl pumpkin_core::results::ProblemSolution,
    variables: &crate::exact_translate::VariableMap,
    encodings: &crate::exact_translate::DomainEncodingMap,
) -> Result<RawSymbolicAssignment, SymbolicProofBackendError> {
    let assignment =
        assignment_from_solution(solution, variables, encodings).map_err(map_translation)?;
    let score = request
        .model()
        .score_assignment(&assignment)
        .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)?
        .evaluated(EvaluationStatus::ModelFeasible);
    Ok(RawSymbolicAssignment { assignment, score })
}

fn pause(
    request: &ValidatedSymbolicCpRequest,
    emitted_count: u64,
    last_assignment: Option<RawSymbolicAssignment>,
    prefix_digest: SymbolicProofStreamDigest,
    backend_identity: &str,
) -> Result<SymbolicProofStreamRunDisposition, SymbolicProofBackendError> {
    let (_count, finished_prefix_digest) = prefix_digest.finish();
    SymbolicProofCheckpoint::from_cursor(
        request,
        backend_identity,
        emitted_count,
        last_assignment,
        finished_prefix_digest,
    )
    .map(SymbolicProofStreamRunDisposition::Paused)
    .map_err(|_error| SymbolicProofBackendError::InvalidEvidence)
}

fn map_translation(error: TranslationFailure) -> SymbolicProofBackendError {
    match error {
        TranslationFailure::Unsupported(message) => {
            SymbolicProofBackendError::Unsupported { message }
        }
        TranslationFailure::Infeasible(_message) => SymbolicProofBackendError::InvalidEvidence,
        TranslationFailure::CandidateSelection(cause) => SymbolicProofBackendError::Unsupported {
            message: cause.to_string(),
        },
    }
}
