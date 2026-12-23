// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Non-authoritative symbolic backend evidence and semantic projection SPI.

#![expect(
    clippy::big_endian_bytes,
    reason = "stream digests use fixed-width big-endian ordinals"
)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{CpAssignment, EvaluatedScore};

use super::{
    CertificateDigest, SymbolicRequestRole, SymbolicRequestValidationError,
    ValidatedSymbolicCpRequest, digest_serialized,
};

/// One backend-emitted assignment and claimed score.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RawSymbolicAssignment {
    /// Full CP assignment.
    pub assignment: CpAssignment,
    /// Backend-reported score, independently recomputed by the checker.
    pub score: EvaluatedScore,
}

/// Non-authoritative proof completion state.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RawSymbolicProofStatus {
    /// Backend claims the full legal solution set was exhausted.
    Exhausted,
    /// Backend stopped at a deterministic replay boundary.
    Interrupted,
    /// Backend stopped without proof.
    Unknown,
    /// Backend returned only its first feasible result.
    FirstFeasible,
}

/// Raw backend evidence; callers cannot turn it directly into authority.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RawSymbolicProofEvidence {
    request_digest: CertificateDigest,
    backend_identity: String,
    checker_identity: String,
    role: SymbolicRequestRole,
    status: RawSymbolicProofStatus,
    assignments: Vec<RawSymbolicAssignment>,
    evidence_digest: CertificateDigest,
}

/// Metadata for a symbolic proof whose assignments were consumed by a
/// streaming checker.  Unlike [`RawSymbolicProofEvidence`], this value never
/// retains the complete solution set.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RawSymbolicProofStreamEvidence {
    request_digest: CertificateDigest,
    backend_identity: String,
    checker_identity: String,
    role: SymbolicRequestRole,
    status: RawSymbolicProofStatus,
    assignment_count: u64,
    evidence_digest: CertificateDigest,
}

/// Incremental digest for streamed assignment evidence.
#[derive(Clone, Debug)]
pub struct SymbolicProofStreamDigest {
    hasher: blake3::Hasher,
    ordinal: u64,
}

impl SymbolicProofStreamDigest {
    /// Starts a digest with the stream domain separator.
    #[must_use]
    pub fn new() -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"constraint-solver/raw-symbolic-proof-stream/v1");
        Self { hasher, ordinal: 0 }
    }

    /// Adds one assignment without retaining prior assignments.
    pub fn push(
        &mut self,
        assignment: &RawSymbolicAssignment,
    ) -> Result<(), SymbolicRequestValidationError> {
        let encoded = serde_json::to_vec(assignment).map_err(|error| {
            SymbolicRequestValidationError::Serialization {
                message: error.to_string(),
            }
        })?;
        self.hasher.update(&self.ordinal.to_be_bytes());
        self.hasher.update(&encoded);
        self.ordinal = self.ordinal.checked_add(1).ok_or_else(|| {
            SymbolicRequestValidationError::Serialization {
                message: "stream assignment count overflowed".to_owned(),
            }
        })?;
        Ok(())
    }

    /// Returns the count and finalized digest.
    pub fn finish(self) -> (u64, CertificateDigest) {
        (
            self.ordinal,
            CertificateDigest::new(*self.hasher.finalize().as_bytes()),
        )
    }
}

impl Default for SymbolicProofStreamDigest {
    fn default() -> Self {
        Self::new()
    }
}

impl RawSymbolicProofEvidence {
    /// Constructs a claimed exhaustive result for independent checking.
    pub fn exhausted(
        request: &ValidatedSymbolicCpRequest,
        backend_identity: impl Into<String>,
        checker_identity: impl Into<String>,
        assignments: Vec<RawSymbolicAssignment>,
    ) -> Result<Self, SymbolicRequestValidationError> {
        Self::new(
            request,
            backend_identity.into(),
            checker_identity.into(),
            RawSymbolicProofStatus::Exhausted,
            assignments,
        )
    }

    /// Constructs interrupted evidence, which can never authorize completion.
    pub fn interrupted(
        request: &ValidatedSymbolicCpRequest,
        backend_identity: impl Into<String>,
        checker_identity: impl Into<String>,
        assignments: Vec<RawSymbolicAssignment>,
    ) -> Result<Self, SymbolicRequestValidationError> {
        Self::new(
            request,
            backend_identity.into(),
            checker_identity.into(),
            RawSymbolicProofStatus::Interrupted,
            assignments,
        )
    }

    fn new(
        request: &ValidatedSymbolicCpRequest,
        backend_identity: String,
        checker_identity: String,
        status: RawSymbolicProofStatus,
        assignments: Vec<RawSymbolicAssignment>,
    ) -> Result<Self, SymbolicRequestValidationError> {
        if backend_identity.trim().is_empty() || checker_identity.trim().is_empty() {
            return Err(SymbolicRequestValidationError::EmptyIdentity {
                field: "raw_evidence_identity",
            });
        }
        let evidence_digest = digest_serialized(
            b"constraint-solver/raw-symbolic-proof/v1",
            &(
                request.request_digest(),
                backend_identity.as_str(),
                checker_identity.as_str(),
                request.role(),
                status,
                &assignments,
            ),
        )?;
        Ok(Self {
            request_digest: request.request_digest().clone(),
            backend_identity,
            checker_identity,
            role: request.role(),
            status,
            assignments,
            evidence_digest,
        })
    }

    /// Returns backend assignments without granting authority.
    #[must_use]
    pub fn assignments(&self) -> &[RawSymbolicAssignment] {
        &self.assignments
    }

    pub(super) const fn request_digest(&self) -> &CertificateDigest {
        &self.request_digest
    }

    pub(super) fn backend_identity(&self) -> &str {
        &self.backend_identity
    }

    pub(super) fn checker_identity(&self) -> &str {
        &self.checker_identity
    }

    pub(super) const fn role(&self) -> SymbolicRequestRole {
        self.role
    }

    pub(super) const fn status(&self) -> RawSymbolicProofStatus {
        self.status
    }

    pub(super) const fn evidence_digest(&self) -> &CertificateDigest {
        &self.evidence_digest
    }
}

impl RawSymbolicProofStreamEvidence {
    /// Constructs authenticated stream metadata after a sink consumed all
    /// assignments.
    pub fn new(
        request: &ValidatedSymbolicCpRequest,
        backend_identity_input: impl Into<String>,
        checker_identity_input: impl Into<String>,
        status: RawSymbolicProofStatus,
        assignment_count: u64,
        evidence_digest: CertificateDigest,
    ) -> Result<Self, SymbolicRequestValidationError> {
        let backend_identity = backend_identity_input.into();
        let checker_identity = checker_identity_input.into();
        if backend_identity.trim().is_empty() || checker_identity.trim().is_empty() {
            return Err(SymbolicRequestValidationError::EmptyIdentity {
                field: "raw_evidence_identity",
            });
        }
        Ok(Self {
            request_digest: request.request_digest().clone(),
            backend_identity,
            checker_identity,
            role: request.role(),
            status,
            assignment_count,
            evidence_digest,
        })
    }

    /// Returns the number of assignments delivered to the streaming sink.
    #[must_use]
    pub const fn assignment_count(&self) -> u64 {
        self.assignment_count
    }

    pub(super) const fn request_digest(&self) -> &CertificateDigest {
        &self.request_digest
    }

    pub(super) fn backend_identity(&self) -> &str {
        &self.backend_identity
    }

    pub(super) fn checker_identity(&self) -> &str {
        &self.checker_identity
    }

    pub(super) const fn role(&self) -> SymbolicRequestRole {
        self.role
    }

    pub(super) const fn status(&self) -> RawSymbolicProofStatus {
        self.status
    }

    pub(super) const fn evidence_digest(&self) -> &CertificateDigest {
        &self.evidence_digest
    }
}

/// Independent semantic projection decision.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SymbolicProjectionDecision {
    /// Retain or alias this semantic action fingerprint.
    Candidate {
        /// Canonical semantic action bytes.
        fingerprint: Vec<u8>,
    },
    /// Reject this legal CP assignment with typed canonical evidence.
    Rejected {
        /// Stable rejection code.
        code: String,
        /// Canonical rejection evidence.
        evidence: Vec<u8>,
    },
}

/// One declared symbolic projection field in manifest order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicProjectedValue {
    variable_id: String,
    value: String,
}

impl SymbolicProjectedValue {
    pub(super) const fn new(variable_id: String, value: String) -> Self {
        Self { variable_id, value }
    }

    /// Returns the declared symbolic variable identity.
    #[must_use]
    pub fn variable_id(&self) -> &str {
        &self.variable_id
    }

    /// Returns the symbolic value.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
}

/// Ordered candidate-identity input containing only declared projection fields.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicOrderedProjection {
    values: Vec<SymbolicProjectedValue>,
}

impl SymbolicOrderedProjection {
    pub(super) const fn new(values: Vec<SymbolicProjectedValue>) -> Self {
        Self { values }
    }

    /// Returns projection fields in manifest-declared order.
    #[must_use]
    pub fn values(&self) -> &[SymbolicProjectedValue] {
        &self.values
    }

    /// Looks up one declared projected value.
    #[must_use]
    pub fn value(&self, variable_id: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|value| value.variable_id == variable_id)
            .map(SymbolicProjectedValue::value)
    }
}

pub(super) fn evaluate_projection(
    request: &ValidatedSymbolicCpRequest,
    evaluator: &impl SymbolicProjectionEvaluator,
    assignment: &RawSymbolicAssignment,
) -> Result<SymbolicProjectionDecision, super::SymbolicProofCheckError> {
    let symbolic = request.symbolic_assignment(&assignment.assignment)?;
    if let Some(SymbolicAssignmentRejection { code, evidence }) =
        evaluator.reject_full_assignment(&symbolic)
    {
        return Ok(SymbolicProjectionDecision::Rejected { code, evidence });
    }
    let ordered = request.ordered_projection(&symbolic)?;
    Ok(evaluator.evaluate(&ordered))
}

/// Typed rejection derived from the full checked symbolic assignment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolicAssignmentRejection {
    /// Stable rejection code.
    pub code: String,
    /// Canonical rejection evidence.
    pub evidence: Vec<u8>,
}

/// Domain-supplied independent projection checker.
pub trait SymbolicProjectionEvaluator {
    /// Must match the request's manifest-owned de-duplication identity.
    fn identity(&self) -> &str;

    /// Optionally rejects a full checked assignment before candidate identity
    /// is computed. This hook cannot produce a candidate fingerprint.
    fn reject_full_assignment(
        &self,
        _assignment: &BTreeMap<String, String>,
    ) -> Option<SymbolicAssignmentRejection> {
        None
    }

    /// Converts only the declared ordered projection into an action identity
    /// or projection-local rejection.
    fn evaluate(&self, projection: &SymbolicOrderedProjection) -> SymbolicProjectionDecision;
}
