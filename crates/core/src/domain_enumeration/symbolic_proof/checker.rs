// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent exhaustive checking for symbolic backend evidence.

#![expect(
    clippy::big_endian_bytes,
    reason = "canonical proof digests use fixed-width big-endian lengths and ordinals"
)]

use std::collections::BTreeSet;

use blake3::Hasher;
use serde::Serialize;
use thiserror::Error;

use super::super::certificate::{CanonicalProjectionDigest, ProjectionDigestBuilder};
use super::assignment_iterator::CanonicalLegalAssignments;
use super::backend_spi::StreamingSymbolicDomainProofBackend;
use super::stream_state::{StreamingCheckState, StreamingProofStats};
use super::{
    CertificateDigest, CompletionCertificate, RawSymbolicAssignment, RawSymbolicProofEvidence,
    RawSymbolicProofStatus, SymbolicProjectionDecision, SymbolicProjectionEvaluator,
    SymbolicProofBackendError, SymbolicProofStreamRunDisposition, SymbolicRequestRole,
    ValidatedSymbolicCpRequest, digest_serialized, hex_digest,
};
use crate::domain_enumeration::{
    OracleContextDigest, SymbolicAllLegalAssignmentsCertificate, SymbolicInfeasibilityCertificate,
    SymbolicTiePolicy, SymbolicValueCertificate,
};

/// Exact independent accounting of legal assignments and semantic projections.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SymbolicProjectionAccounting {
    /// Full legal CP assignments.
    pub legal_assignment_count: u64,
    /// First retained occurrence of each semantic action.
    pub retained_projection_count: u64,
    /// Legal CP assignments rejected by the semantic evaluator.
    pub rejected_projection_count: u64,
    /// Later occurrences converging on a retained semantic action.
    pub aliased_projection_count: u64,
    /// Canonical full-assignment accounting digest.
    pub assignment_digest: CertificateDigest,
    /// Canonical projection/rejection/alias occurrence digest.
    pub projection_digest: CertificateDigest,
    /// Canonical digest of retained projections only.
    pub retained_projection_digest: CanonicalProjectionDigest,
}

/// Opaque checked symbolic completion, constructible only by exhaustive checking.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedSymbolicCompletion {
    context_digest: OracleContextDigest,
    scope: crate::domain_enumeration::DomainScope,
    certificate: CompletionCertificate,
    accounting: SymbolicProjectionAccounting,
}

impl CheckedSymbolicCompletion {
    pub(super) const fn new(
        context_digest: OracleContextDigest,
        scope: crate::domain_enumeration::DomainScope,
        certificate: CompletionCertificate,
        accounting: SymbolicProjectionAccounting,
    ) -> Self {
        Self {
            context_digest,
            scope,
            certificate,
            accounting,
        }
    }

    /// Returns the independently constructed certificate candidate.
    #[must_use]
    pub const fn certificate(&self) -> &CompletionCertificate {
        &self.certificate
    }

    /// Returns recomputed assignment and projection accounting.
    #[must_use]
    pub const fn accounting(&self) -> &SymbolicProjectionAccounting {
        &self.accounting
    }

    /// Returns the action count only for transition-compatible proof variants.
    #[must_use]
    pub const fn action_count(&self) -> Option<u64> {
        match &self.certificate {
            CompletionCertificate::SymbolicAllLegalAssignments(certificate) => {
                Some(certificate.retained_projection_count)
            }
            CompletionCertificate::SymbolicInfeasibility(_) => Some(0),
            CompletionCertificate::CompleteFinite(_)
            | CompletionCertificate::SymbolicValueOptimality(_)
            | CompletionCertificate::Sampled(_)
            | CompletionCertificate::Hybrid(_)
            | CompletionCertificate::Aggregate(_) => None,
        }
    }

    pub(in crate::domain_enumeration) fn into_parts(
        self,
    ) -> (
        OracleContextDigest,
        crate::domain_enumeration::DomainScope,
        CompletionCertificate,
    ) {
        (self.context_digest, self.scope, self.certificate)
    }
}

/// Exhaustive checker separated from every backend solving path.
#[derive(Clone, Debug)]
pub struct ExhaustiveSymbolicProofChecker<P> {
    projection: P,
}

impl<P> ExhaustiveSymbolicProofChecker<P>
where
    P: SymbolicProjectionEvaluator,
{
    /// Creates a checker around one manifest-identified semantic evaluator.
    #[must_use]
    pub const fn new(projection: P) -> Self {
        Self { projection }
    }

    /// Recomputes the full legal solution set, scores, ties, and projections.
    pub fn check(
        &self,
        request: &ValidatedSymbolicCpRequest,
        evidence: &RawSymbolicProofEvidence,
    ) -> Result<CheckedSymbolicCompletion, SymbolicProofCheckError> {
        self.validate_envelope(request, evidence)?;
        let expected = enumerate_legal(request)?;
        let actual = canonical_assignment_refs(evidence.assignments())?;
        if actual.len() != expected.len()
            || actual
                .iter()
                .zip(&expected)
                .any(|(actual_assignment, expected_assignment)| {
                    *actual_assignment != expected_assignment
                })
        {
            return Err(SymbolicProofCheckError::IncompleteOrForeignEvidence);
        }
        let accounting = self.account_projections(request, &expected)?;
        let certificate = construct_certificate(request, evidence, &expected, &accounting)?;
        Ok(CheckedSymbolicCompletion {
            context_digest: request.context_digest.clone(),
            scope: request.scope.clone(),
            certificate,
            accounting,
        })
    }

    /// Checks canonical backend evidence while retaining only aggregate proof
    /// state and the declared projection fingerprint set.
    pub fn check_stream<B>(
        &self,
        backend: &B,
        request: &ValidatedSymbolicCpRequest,
        checkpoint: Option<&super::SymbolicProofCheckpoint>,
        work_limit: u64,
    ) -> Result<CheckedSymbolicCompletion, SymbolicProofCheckError>
    where
        B: StreamingSymbolicDomainProofBackend,
    {
        self.check_stream_with_stats(backend, request, checkpoint, work_limit)
            .map(|(checked, _stats)| checked)
    }

    /// Streaming check variant exposing bounded-retention diagnostics.
    pub fn check_stream_with_stats<B>(
        &self,
        backend: &B,
        request: &ValidatedSymbolicCpRequest,
        checkpoint: Option<&super::SymbolicProofCheckpoint>,
        work_limit: u64,
    ) -> Result<(CheckedSymbolicCompletion, StreamingProofStats), SymbolicProofCheckError>
    where
        B: StreamingSymbolicDomainProofBackend,
    {
        let expected = CanonicalLegalAssignments::new(request)?;
        let mut state = StreamingCheckState::new(request, expected, backend.backend_identity())?;
        let mut check_error = None;
        let backend_result =
            backend.run_symbolic_proof_stream(request, checkpoint, work_limit, &mut |assignment| {
                match state.accept(request, &self.projection, assignment) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        check_error = Some(error);
                        Err(SymbolicProofBackendError::InvalidEvidence)
                    }
                }
            });
        if let Some(error) = check_error {
            return Err(error);
        }
        let disposition =
            backend_result.map_err(|_error| SymbolicProofCheckError::BackendFailure)?;
        let SymbolicProofStreamRunDisposition::Exhausted(evidence) = disposition else {
            return Err(SymbolicProofCheckError::NotExhausted);
        };
        if evidence.request_digest() != request.request_digest()
            || evidence.role() != request.role()
            || evidence.checker_identity() != request.checker_identity()
            || evidence.backend_identity() != backend.backend_identity()
            || self.projection.identity() != request.projection_identity()
        {
            return Err(SymbolicProofCheckError::IdentityMismatch);
        }
        state.finish(request, &evidence)
    }

    fn validate_envelope(
        &self,
        request: &ValidatedSymbolicCpRequest,
        evidence: &RawSymbolicProofEvidence,
    ) -> Result<(), SymbolicProofCheckError> {
        if evidence.status() != RawSymbolicProofStatus::Exhausted {
            return Err(SymbolicProofCheckError::NotExhausted);
        }
        if evidence.request_digest() != request.request_digest()
            || evidence.role() != request.role()
            || evidence.checker_identity() != request.checker_identity()
            || self.projection.identity() != request.projection_identity()
        {
            return Err(SymbolicProofCheckError::IdentityMismatch);
        }
        let recomputed = digest_serialized(
            b"constraint-solver/raw-symbolic-proof/v1",
            &(
                request.request_digest(),
                evidence.backend_identity(),
                evidence.checker_identity(),
                evidence.role(),
                evidence.status(),
                evidence.assignments(),
            ),
        )?;
        if recomputed != *evidence.evidence_digest() {
            return Err(SymbolicProofCheckError::CorruptEvidence);
        }
        Ok(())
    }
    fn account_projections(
        &self,
        request: &ValidatedSymbolicCpRequest,
        assignments: &[RawSymbolicAssignment],
    ) -> Result<SymbolicProjectionAccounting, SymbolicProofCheckError> {
        let assignment_digest = digest_serialized(
            b"constraint-solver/checked-symbolic-assignments/v1",
            assignments,
        )?;
        let mut seen = BTreeSet::new();
        let mut retained = 0_u64;
        let mut rejected = 0_u64;
        let mut aliased = 0_u64;
        let mut hasher = Hasher::new();
        hasher.update(b"constraint-solver/checked-symbolic-projections/v1");
        let mut retained_hasher = ProjectionDigestBuilder::new();
        for (ordinal, raw) in assignments.iter().enumerate() {
            let decision = super::evidence::evaluate_projection(request, &self.projection, raw)?;
            hasher.update(
                &u64::try_from(ordinal)
                    .map_err(|_error| SymbolicProofCheckError::ArithmeticOverflow)?
                    .to_be_bytes(),
            );
            match decision {
                SymbolicProjectionDecision::Candidate { fingerprint } => {
                    if seen.insert(fingerprint.clone()) {
                        retained = checked_increment(retained)?;
                        hasher.update(&[0]);
                        retained_hasher
                            .push(&fingerprint)
                            .map_err(|_error| SymbolicProofCheckError::ArithmeticOverflow)?;
                    } else {
                        aliased = checked_increment(aliased)?;
                        hasher.update(&[1]);
                    }
                    update_len_prefixed(&mut hasher, &fingerprint)?;
                }
                SymbolicProjectionDecision::Rejected { code, evidence } => {
                    rejected = checked_increment(rejected)?;
                    hasher.update(&[2]);
                    update_len_prefixed(&mut hasher, code.as_bytes())?;
                    update_len_prefixed(&mut hasher, &evidence)?;
                }
            }
        }
        let legal_assignment_count = u64::try_from(assignments.len())
            .map_err(|_error| SymbolicProofCheckError::ArithmeticOverflow)?;
        if retained
            .checked_add(rejected)
            .and_then(|count| count.checked_add(aliased))
            != Some(legal_assignment_count)
        {
            return Err(SymbolicProofCheckError::ArithmeticOverflow);
        }
        Ok(SymbolicProjectionAccounting {
            legal_assignment_count,
            retained_projection_count: retained,
            rejected_projection_count: rejected,
            aliased_projection_count: aliased,
            assignment_digest,
            projection_digest: CertificateDigest::new(*hasher.finalize().as_bytes()),
            retained_projection_digest: retained_hasher.finish(),
        })
    }
}

fn enumerate_legal(
    request: &ValidatedSymbolicCpRequest,
) -> Result<Vec<RawSymbolicAssignment>, SymbolicProofCheckError> {
    let mut assignments = Vec::new();
    let mut iterator = CanonicalLegalAssignments::new(request)?;
    while let Some(assignment) = iterator.next()? {
        assignments.push(assignment);
    }
    canonicalize_assignments(&mut assignments)?;
    Ok(assignments)
}

fn canonicalize_assignments(
    assignments: &mut [RawSymbolicAssignment],
) -> Result<(), SymbolicProofCheckError> {
    assignments.sort_by(|left, right| left.assignment.values.cmp(&right.assignment.values));
    if assignments
        .windows(2)
        .any(|pair| matches!(pair, [left, right] if left.assignment == right.assignment))
    {
        return Err(SymbolicProofCheckError::DuplicateAssignment);
    }
    Ok(())
}

fn canonical_assignment_refs(
    assignments: &[RawSymbolicAssignment],
) -> Result<Vec<&RawSymbolicAssignment>, SymbolicProofCheckError> {
    let mut canonical = assignments.iter().collect::<Vec<_>>();
    canonical.sort_by(|left, right| left.assignment.values.cmp(&right.assignment.values));
    if canonical
        .windows(2)
        .any(|pair| matches!(pair, [left, right] if left.assignment == right.assignment))
    {
        return Err(SymbolicProofCheckError::DuplicateAssignment);
    }
    Ok(canonical)
}

fn construct_certificate(
    request: &ValidatedSymbolicCpRequest,
    evidence: &RawSymbolicProofEvidence,
    assignments: &[RawSymbolicAssignment],
    accounting: &SymbolicProjectionAccounting,
) -> Result<CompletionCertificate, SymbolicProofCheckError> {
    let model_identity = request.model_identity()?;
    let checked_evidence_digest = digest_serialized(
        b"constraint-solver/checked-symbolic-backend-evidence/v1",
        &(
            request.request_digest(),
            evidence.backend_identity(),
            evidence.checker_identity(),
            evidence.role(),
            assignments,
        ),
    )?;
    if assignments.is_empty() {
        return Ok(CompletionCertificate::SymbolicInfeasibility(
            SymbolicInfeasibilityCertificate {
                manifest_identity: request.manifest_identity().clone(),
                model_identity,
                backend_identity: evidence.backend_identity().to_owned(),
                checker_identity: evidence.checker_identity().to_owned(),
                proof_digest: checked_evidence_digest,
                retained_projection_digest: accounting.retained_projection_digest.clone(),
            },
        ));
    }
    match request.role() {
        SymbolicRequestRole::ValueOracle => {
            let objective = request
                .objective()
                .ok_or(SymbolicProofCheckError::MissingObjective)?;
            let best_values = assignments
                .iter()
                .map(|assignment| assignment.score.score.values())
                .min()
                .ok_or(SymbolicProofCheckError::InvalidAssignment)?;
            let mut ties = assignments
                .iter()
                .filter(|assignment| assignment.score.score.values() == best_values)
                .collect::<Vec<_>>();
            if objective.tie_policy == SymbolicTiePolicy::CanonicalRepresentative {
                ties.truncate(1);
            }
            let returned_assignment_identity = hex_digest(digest_serialized(
                b"constraint-solver/symbolic-optimal-ties/v1",
                &ties,
            )?);
            Ok(CompletionCertificate::SymbolicValueOptimality(
                SymbolicValueCertificate {
                    manifest_identity: request.manifest_identity().clone(),
                    model_identity,
                    objective_identity: objective.objective_identity.clone(),
                    backend_identity: evidence.backend_identity().to_owned(),
                    checker_identity: evidence.checker_identity().to_owned(),
                    returned_assignment_identity,
                    proof_digest: digest_serialized(
                        b"constraint-solver/checked-symbolic-value/v1",
                        &(accounting, &checked_evidence_digest),
                    )?,
                },
            ))
        }
        SymbolicRequestRole::ExhaustiveTree => {
            Ok(CompletionCertificate::SymbolicAllLegalAssignments(
                SymbolicAllLegalAssignmentsCertificate {
                    manifest_identity: request.manifest_identity().clone(),
                    model_identity,
                    backend_identity: evidence.backend_identity().to_owned(),
                    checker_identity: evidence.checker_identity().to_owned(),
                    blocking_policy_identity: "full-assignment/projected-dedup/v1".to_owned(),
                    full_assignment_count: accounting.legal_assignment_count,
                    retained_projection_count: accounting.retained_projection_count,
                    rejected_projection_count: accounting.rejected_projection_count,
                    aliased_projection_count: accounting.aliased_projection_count,
                    full_assignment_digest: accounting.assignment_digest.clone(),
                    projection_digest: accounting.projection_digest.clone(),
                    retained_projection_digest: accounting.retained_projection_digest.clone(),
                    exhaustion_proof_digest: digest_serialized(
                        b"constraint-solver/checked-symbolic-exhaustion/v1",
                        &(accounting, &checked_evidence_digest),
                    )?,
                },
            ))
        }
    }
}

pub(super) fn checked_increment(value: u64) -> Result<u64, SymbolicProofCheckError> {
    value
        .checked_add(1)
        .ok_or(SymbolicProofCheckError::ArithmeticOverflow)
}

pub(super) fn update_len_prefixed(
    hasher: &mut Hasher,
    value: &[u8],
) -> Result<(), SymbolicProofCheckError> {
    let length =
        u64::try_from(value.len()).map_err(|_error| SymbolicProofCheckError::ArithmeticOverflow)?;
    hasher.update(&length.to_be_bytes());
    hasher.update(value);
    Ok(())
}

/// Fail-closed independent proof-checking failures.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum SymbolicProofCheckError {
    /// Evidence is paused, unknown, or first-feasible.
    #[error("symbolic backend evidence did not prove exhaustion")]
    NotExhausted,
    /// Request, role, checker, or projection identity differs.
    #[error("symbolic proof identity does not match the validated request")]
    IdentityMismatch,
    /// Evidence digest does not match its content.
    #[error("symbolic proof evidence digest is corrupt")]
    CorruptEvidence,
    /// Backend assignments differ from independent exhaustive enumeration.
    #[error("symbolic evidence is incomplete, stale, or foreign")]
    IncompleteOrForeignEvidence,
    /// Backend repeated a full assignment.
    #[error("symbolic evidence contains a duplicate full assignment")]
    DuplicateAssignment,
    /// Assignment could not be checked, scored, or mapped.
    #[error("symbolic assignment is invalid")]
    InvalidAssignment,
    /// Value request lost its objective contract.
    #[error("value proof has no objective policy")]
    MissingObjective,
    /// Fixed-width accounting overflowed.
    #[error("symbolic proof accounting overflowed")]
    ArithmeticOverflow,
    /// Canonical encoding failed.
    #[error("symbolic proof encoding failed")]
    Encoding,
    /// Backend execution failed before proof completion.
    #[error("symbolic proof backend failed during streaming")]
    BackendFailure,
    /// Streaming value proof cannot retain an unbounded tie set under this policy.
    #[error("streaming value proof requires canonical representative tie policy")]
    StreamingTiePolicyUnsupported,
}

impl From<super::SymbolicRequestValidationError> for SymbolicProofCheckError {
    fn from(_error: super::SymbolicRequestValidationError) -> Self {
        Self::Encoding
    }
}
