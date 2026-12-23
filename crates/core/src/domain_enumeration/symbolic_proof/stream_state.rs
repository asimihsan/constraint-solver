// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Bounded-memory streaming proof checking state.

#![expect(
    clippy::big_endian_bytes,
    reason = "stream digests use fixed-width big-endian ordinals"
)]

use std::collections::BTreeSet;

use blake3::Hasher;
use serde::Serialize;

use super::super::certificate::ProjectionDigestBuilder;
use super::assignment_iterator::CanonicalLegalAssignments;
use super::checker::{
    CheckedSymbolicCompletion, SymbolicProjectionAccounting, SymbolicProofCheckError,
    checked_increment, update_len_prefixed,
};
use super::evidence::evaluate_projection;
use super::{
    CertificateDigest, CompletionCertificate, RawSymbolicAssignment, RawSymbolicProofStatus,
    RawSymbolicProofStreamEvidence, SymbolicProjectionDecision, SymbolicProjectionEvaluator,
    SymbolicProofStreamDigest, SymbolicRequestRole, ValidatedSymbolicCpRequest, digest_serialized,
    hex_digest,
};
use crate::domain_enumeration::{
    SymbolicAllLegalAssignmentsCertificate, SymbolicInfeasibilityCertificate, SymbolicTiePolicy,
    SymbolicValueCertificate,
};

struct ArrayDigest {
    hasher: Hasher,
    first: bool,
    closing_brackets: u8,
}

impl ArrayDigest {
    fn new(prefix: &[u8]) -> Self {
        let mut hasher = Hasher::new();
        hasher.update(prefix);
        hasher.update(b"[");
        Self {
            hasher,
            first: true,
            closing_brackets: 1,
        }
    }

    fn from_tuple_prefix(prefix: &[u8]) -> Self {
        let mut hasher = Hasher::new();
        hasher.update(prefix);
        hasher.update(b"[");
        Self {
            hasher,
            first: true,
            closing_brackets: 2,
        }
    }

    fn push<T: Serialize>(&mut self, value: &T) -> Result<(), SymbolicProofCheckError> {
        let encoded =
            serde_json::to_vec(value).map_err(|_error| SymbolicProofCheckError::Encoding)?;
        if !self.first {
            self.hasher.update(b",");
        }
        self.first = false;
        self.hasher.update(&encoded);
        Ok(())
    }

    fn finish(mut self) -> CertificateDigest {
        for _closing in 0..self.closing_brackets {
            self.hasher.update(b"]");
        }
        CertificateDigest::new(*self.hasher.finalize().as_bytes())
    }
}

pub(super) struct StreamingCheckState<'request> {
    expected: CanonicalLegalAssignments<'request>,
    seen: BTreeSet<Vec<u8>>,
    legal_assignment_count: u64,
    retained_projection_count: u64,
    rejected_projection_count: u64,
    aliased_projection_count: u64,
    assignment_digest: ArrayDigest,
    projection_hasher: Hasher,
    retained_projection_hasher: ProjectionDigestBuilder,
    checked_evidence_digest: ArrayDigest,
    raw_evidence_digest: SymbolicProofStreamDigest,
    best_score: Option<Vec<i64>>,
    ties_digest: ArrayDigest,
    tie_count: u64,
    tie_policy: Option<SymbolicTiePolicy>,
    max_assignment_retention: u64,
    max_projection_retention: u64,
}

/// Peak retention counters from one streaming proof check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StreamingProofStats {
    /// Maximum number of full assignments retained simultaneously.
    pub max_assignments_retained: u64,
    /// Maximum number of distinct projected fingerprints retained.
    pub max_projection_fingerprints: u64,
}

impl<'request> StreamingCheckState<'request> {
    pub(super) fn new(
        request: &'request ValidatedSymbolicCpRequest,
        expected: CanonicalLegalAssignments<'request>,
        backend_identity: &str,
    ) -> Result<Self, SymbolicProofCheckError> {
        let mut projection_hasher = Hasher::new();
        projection_hasher.update(b"constraint-solver/checked-symbolic-projections/v1");
        let mut checked_prefix = serde_json::to_vec(&(
            request.request_digest(),
            backend_identity,
            request.checker_identity(),
            request.role(),
            &Vec::<RawSymbolicAssignment>::new(),
        ))
        .map_err(|_error| SymbolicProofCheckError::Encoding)?;
        if checked_prefix.pop() != Some(b']')
            || checked_prefix.pop() != Some(b']')
            || checked_prefix.pop() != Some(b'[')
        {
            return Err(SymbolicProofCheckError::Encoding);
        }
        let mut checked_domain_prefix =
            b"constraint-solver/checked-symbolic-backend-evidence/v1".to_vec();
        checked_domain_prefix.extend_from_slice(&checked_prefix);
        let checked_evidence_digest = ArrayDigest::from_tuple_prefix(&checked_domain_prefix);
        Ok(Self {
            expected,
            seen: BTreeSet::new(),
            legal_assignment_count: 0,
            retained_projection_count: 0,
            rejected_projection_count: 0,
            aliased_projection_count: 0,
            assignment_digest: ArrayDigest::new(
                b"constraint-solver/checked-symbolic-assignments/v1",
            ),
            projection_hasher,
            retained_projection_hasher: ProjectionDigestBuilder::new(),
            checked_evidence_digest,
            raw_evidence_digest: SymbolicProofStreamDigest::new(),
            best_score: None,
            ties_digest: ArrayDigest::new(b"constraint-solver/symbolic-optimal-ties/v1"),
            tie_count: 0,
            tie_policy: request.objective().map(|objective| objective.tie_policy),
            max_assignment_retention: 0,
            max_projection_retention: 0,
        })
    }

    pub(super) fn accept(
        &mut self,
        request: &ValidatedSymbolicCpRequest,
        projection: &impl SymbolicProjectionEvaluator,
        assignment: RawSymbolicAssignment,
    ) -> Result<(), SymbolicProofCheckError> {
        let expected = self
            .expected
            .next()?
            .ok_or(SymbolicProofCheckError::IncompleteOrForeignEvidence)?;
        self.max_assignment_retention = 2;
        if assignment != expected {
            return Err(SymbolicProofCheckError::IncompleteOrForeignEvidence);
        }
        self.assignment_digest.push(&assignment)?;
        self.checked_evidence_digest.push(&assignment)?;
        let ordinal = self.legal_assignment_count;
        self.raw_evidence_digest
            .push(&assignment)
            .map_err(|_error| SymbolicProofCheckError::Encoding)?;
        self.legal_assignment_count = checked_increment(self.legal_assignment_count)?;
        let decision = evaluate_projection(request, projection, &assignment)?;
        self.account_projection(ordinal, decision)?;
        self.max_projection_retention = self.max_projection_retention.max(
            u64::try_from(self.seen.len())
                .map_err(|_error| SymbolicProofCheckError::ArithmeticOverflow)?,
        );
        if request.role() == SymbolicRequestRole::ValueOracle {
            let values = assignment.score.score.values();
            match &self.best_score {
                None => {
                    self.best_score = Some(values.to_vec());
                    self.ties_digest.push(&assignment)?;
                    self.tie_count = 1;
                }
                Some(best) if values < best.as_slice() => {
                    self.best_score = Some(values.to_vec());
                    self.ties_digest =
                        ArrayDigest::new(b"constraint-solver/symbolic-optimal-ties/v1");
                    self.ties_digest.push(&assignment)?;
                    self.tie_count = 1;
                }
                Some(best) if values == *best => {
                    if self.tie_policy == Some(SymbolicTiePolicy::AllOptimalTies) {
                        self.ties_digest.push(&assignment)?;
                    }
                    self.tie_count = checked_increment(self.tie_count)?;
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    fn account_projection(
        &mut self,
        ordinal: u64,
        decision: SymbolicProjectionDecision,
    ) -> Result<(), SymbolicProofCheckError> {
        self.projection_hasher.update(&ordinal.to_be_bytes());
        match decision {
            SymbolicProjectionDecision::Candidate { fingerprint } => {
                if self.seen.insert(fingerprint.clone()) {
                    self.retained_projection_count =
                        checked_increment(self.retained_projection_count)?;
                    self.projection_hasher.update(&[0]);
                    self.retained_projection_hasher
                        .push(&fingerprint)
                        .map_err(|_error| SymbolicProofCheckError::ArithmeticOverflow)?;
                } else {
                    self.aliased_projection_count =
                        checked_increment(self.aliased_projection_count)?;
                    self.projection_hasher.update(&[1]);
                }
                update_len_prefixed(&mut self.projection_hasher, &fingerprint)?;
            }
            SymbolicProjectionDecision::Rejected { code, evidence } => {
                self.rejected_projection_count = checked_increment(self.rejected_projection_count)?;
                self.projection_hasher.update(&[2]);
                update_len_prefixed(&mut self.projection_hasher, code.as_bytes())?;
                update_len_prefixed(&mut self.projection_hasher, &evidence)?;
            }
        }
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        request: &ValidatedSymbolicCpRequest,
        evidence: &RawSymbolicProofStreamEvidence,
    ) -> Result<(CheckedSymbolicCompletion, StreamingProofStats), SymbolicProofCheckError> {
        if evidence.status() != RawSymbolicProofStatus::Exhausted
            || evidence.assignment_count() != self.legal_assignment_count
        {
            return Err(SymbolicProofCheckError::IncompleteOrForeignEvidence);
        }
        if self.expected.next()?.is_some() {
            return Err(SymbolicProofCheckError::IncompleteOrForeignEvidence);
        }
        let (stream_count, actual_raw_digest) = self.raw_evidence_digest.finish();
        if stream_count != self.legal_assignment_count {
            return Err(SymbolicProofCheckError::ArithmeticOverflow);
        }
        if actual_raw_digest != *evidence.evidence_digest() {
            return Err(SymbolicProofCheckError::CorruptEvidence);
        }
        let accounting = SymbolicProjectionAccounting {
            legal_assignment_count: self.legal_assignment_count,
            retained_projection_count: self.retained_projection_count,
            rejected_projection_count: self.rejected_projection_count,
            aliased_projection_count: self.aliased_projection_count,
            assignment_digest: self.assignment_digest.finish(),
            projection_digest: CertificateDigest::new(
                *self.projection_hasher.finalize().as_bytes(),
            ),
            retained_projection_digest: self.retained_projection_hasher.finish(),
        };
        let checked_evidence_digest = self.checked_evidence_digest.finish();
        let model_identity = request.model_identity()?;
        let certificate = if self.legal_assignment_count == 0 {
            CompletionCertificate::SymbolicInfeasibility(SymbolicInfeasibilityCertificate {
                manifest_identity: request.manifest_identity().clone(),
                model_identity,
                backend_identity: evidence.backend_identity().to_owned(),
                checker_identity: evidence.checker_identity().to_owned(),
                proof_digest: checked_evidence_digest,
                retained_projection_digest: accounting.retained_projection_digest.clone(),
            })
        } else {
            match request.role() {
                SymbolicRequestRole::ValueOracle => {
                    let objective = request
                        .objective()
                        .ok_or(SymbolicProofCheckError::MissingObjective)?;
                    let ties_digest = self.ties_digest.finish();
                    CompletionCertificate::SymbolicValueOptimality(SymbolicValueCertificate {
                        manifest_identity: request.manifest_identity().clone(),
                        model_identity,
                        objective_identity: objective.objective_identity.clone(),
                        backend_identity: evidence.backend_identity().to_owned(),
                        checker_identity: evidence.checker_identity().to_owned(),
                        returned_assignment_identity: hex_digest(ties_digest),
                        proof_digest: digest_serialized(
                            b"constraint-solver/checked-symbolic-value/v1",
                            &(&accounting, &checked_evidence_digest),
                        )?,
                    })
                }
                SymbolicRequestRole::ExhaustiveTree => {
                    CompletionCertificate::SymbolicAllLegalAssignments(
                        SymbolicAllLegalAssignmentsCertificate {
                            manifest_identity: request.manifest_identity().clone(),
                            model_identity,
                            backend_identity: evidence.backend_identity().to_owned(),
                            checker_identity: evidence.checker_identity().to_owned(),
                            blocking_policy_identity: "full-assignment/projected-dedup/v1"
                                .to_owned(),
                            full_assignment_count: accounting.legal_assignment_count,
                            retained_projection_count: accounting.retained_projection_count,
                            rejected_projection_count: accounting.rejected_projection_count,
                            aliased_projection_count: accounting.aliased_projection_count,
                            full_assignment_digest: accounting.assignment_digest.clone(),
                            projection_digest: accounting.projection_digest.clone(),
                            retained_projection_digest: accounting
                                .retained_projection_digest
                                .clone(),
                            exhaustion_proof_digest: digest_serialized(
                                b"constraint-solver/checked-symbolic-exhaustion/v1",
                                &(&accounting, &checked_evidence_digest),
                            )?,
                        },
                    )
                }
            }
        };
        let checked = CheckedSymbolicCompletion::new(
            request.context_digest.clone(),
            request.scope.clone(),
            certificate,
            accounting,
        );
        Ok((
            checked,
            StreamingProofStats {
                max_assignments_retained: self.max_assignment_retention,
                max_projection_fingerprints: self.max_projection_retention,
            },
        ))
    }
}
