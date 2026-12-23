// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Streaming backend cursor and non-authoritative proof SPI.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{
    CertificateDigest, RawSymbolicAssignment, RawSymbolicProofEvidence,
    RawSymbolicProofStreamEvidence, SymbolicProofStreamDigest, SymbolicRequestValidationError,
    ValidatedSymbolicCpRequest, digest_serialized,
};

/// Deterministic replay checkpoint for one validated symbolic request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SymbolicProofCheckpoint {
    request_digest: CertificateDigest,
    backend_identity: String,
    checker_identity: String,
    emitted_count: u64,
    last_assignment: Option<RawSymbolicAssignment>,
    /// Digest of the assignments already consumed by the backend.
    prefix_digest: CertificateDigest,
    checkpoint_digest: CertificateDigest,
}

#[derive(Deserialize)]
struct SymbolicProofCheckpointWire {
    request_digest: CertificateDigest,
    backend_identity: String,
    checker_identity: String,
    emitted_count: u64,
    last_assignment: Option<RawSymbolicAssignment>,
    prefix_digest: CertificateDigest,
    checkpoint_digest: CertificateDigest,
}

impl SymbolicProofCheckpoint {
    /// Seals the exact emitted assignment prefix for deterministic replay.
    pub fn new(
        request: &ValidatedSymbolicCpRequest,
        backend_identity: impl Into<String>,
        assignments: Vec<RawSymbolicAssignment>,
    ) -> Result<Self, SymbolicRequestValidationError> {
        let backend = backend_identity.into();
        if backend.trim().is_empty() {
            return Err(SymbolicRequestValidationError::EmptyIdentity {
                field: "checkpoint_backend_identity",
            });
        }
        let emitted_count = u64::try_from(assignments.len()).map_err(|_error| {
            SymbolicRequestValidationError::Serialization {
                message: "checkpoint assignment count overflowed".to_owned(),
            }
        })?;
        let last_assignment = assignments.last().cloned();
        let mut stream_digest = SymbolicProofStreamDigest::new();
        for assignment in &assignments {
            stream_digest.push(assignment)?;
        }
        let (stream_count, prefix_digest) = stream_digest.finish();
        if stream_count != emitted_count {
            return Err(SymbolicRequestValidationError::Serialization {
                message: "checkpoint stream count disagrees with assignment count".to_owned(),
            });
        }
        Self::from_cursor(
            request,
            backend,
            emitted_count,
            last_assignment,
            prefix_digest,
        )
    }

    /// Creates a bounded-memory checkpoint from an authenticated cursor.
    pub fn from_cursor(
        request: &ValidatedSymbolicCpRequest,
        backend_identity: impl Into<String>,
        emitted_count: u64,
        last_assignment: Option<RawSymbolicAssignment>,
        prefix_digest: CertificateDigest,
    ) -> Result<Self, SymbolicRequestValidationError> {
        let backend = backend_identity.into();
        if backend.trim().is_empty() {
            return Err(SymbolicRequestValidationError::EmptyIdentity {
                field: "checkpoint_backend_identity",
            });
        }
        if (emitted_count == 0) != last_assignment.is_none() {
            return Err(SymbolicRequestValidationError::Serialization {
                message: "checkpoint cursor count and last assignment disagree".to_owned(),
            });
        }
        let checkpoint_digest = digest_serialized(
            b"constraint-solver/symbolic-proof-checkpoint/v2",
            &(
                request.request_digest(),
                backend.as_str(),
                request.checker_identity(),
                emitted_count,
                &last_assignment,
                &prefix_digest,
            ),
        )?;
        Ok(Self {
            request_digest: request.request_digest().clone(),
            backend_identity: backend,
            checker_identity: request.checker_identity().to_owned(),
            emitted_count,
            last_assignment,
            prefix_digest,
            checkpoint_digest,
        })
    }

    /// Encodes the portable checkpoint.
    pub fn encode(&self) -> Result<Vec<u8>, SymbolicRequestValidationError> {
        serde_json::to_vec(self).map_err(|error| SymbolicRequestValidationError::Serialization {
            message: error.to_string(),
        })
    }

    /// Decodes and validates the checkpoint's self-authenticating prefix digest.
    pub fn decode(encoded: &[u8]) -> Result<Self, SymbolicProofBackendError> {
        let wire: SymbolicProofCheckpointWire = serde_json::from_slice(encoded)
            .map_err(|_error| SymbolicProofBackendError::CorruptCheckpoint)?;
        let checkpoint = Self {
            request_digest: wire.request_digest,
            backend_identity: wire.backend_identity,
            checker_identity: wire.checker_identity,
            emitted_count: wire.emitted_count,
            last_assignment: wire.last_assignment,
            prefix_digest: wire.prefix_digest,
            checkpoint_digest: wire.checkpoint_digest,
        };
        checkpoint.validate_digest()?;
        Ok(checkpoint)
    }

    /// Returns the number of assignments already consumed by the backend.
    #[must_use]
    pub const fn emitted_count(&self) -> u64 {
        self.emitted_count
    }

    /// Returns the last authenticated assignment, when the cursor is non-empty.
    #[must_use]
    pub const fn last_assignment(&self) -> Option<&RawSymbolicAssignment> {
        self.last_assignment.as_ref()
    }

    /// Returns the authenticated digest of the consumed assignment prefix.
    #[must_use]
    pub const fn prefix_digest(&self) -> &CertificateDigest {
        &self.prefix_digest
    }

    /// Rejects stale request/backend/checker substitution before replay.
    pub fn validate_for(
        &self,
        request: &ValidatedSymbolicCpRequest,
        backend_identity: &str,
    ) -> Result<(), SymbolicProofBackendError> {
        self.validate_digest()?;
        if self.request_digest != *request.request_digest()
            || self.backend_identity != backend_identity
            || self.checker_identity != request.checker_identity()
        {
            return Err(SymbolicProofBackendError::StaleCheckpoint);
        }
        Ok(())
    }

    fn validate_digest(&self) -> Result<(), SymbolicProofBackendError> {
        let expected = digest_serialized(
            b"constraint-solver/symbolic-proof-checkpoint/v2",
            &(
                &self.request_digest,
                self.backend_identity.as_str(),
                self.checker_identity.as_str(),
                self.emitted_count,
                &self.last_assignment,
                &self.prefix_digest,
            ),
        )
        .map_err(|_error| SymbolicProofBackendError::CorruptCheckpoint)?;
        if expected != self.checkpoint_digest {
            return Err(SymbolicProofBackendError::CorruptCheckpoint);
        }
        Ok(())
    }
}

/// Closed result of one work-limited symbolic backend run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SymbolicProofRunDisposition {
    /// The backend claims full exhaustion; independent checking is still required.
    Exhausted(RawSymbolicProofEvidence),
    /// Exact emitted prefix can resume later.
    Paused(SymbolicProofCheckpoint),
}

/// Result of a bounded-memory symbolic proof run.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SymbolicProofStreamRunDisposition {
    /// The sink consumed every assignment and the backend claims exhaustion.
    Exhausted(RawSymbolicProofStreamEvidence),
    /// Exact cursor can resume later.
    Paused(SymbolicProofCheckpoint),
}

/// Role-specific exact symbolic backend SPI.
pub trait SymbolicDomainProofBackend {
    /// Stable backend implementation/configuration identity.
    fn backend_identity(&self) -> &'static str;

    /// Executes at most `work_limit` new assignments, replaying an optional prefix.
    fn run_symbolic_proof(
        &self,
        request: &ValidatedSymbolicCpRequest,
        checkpoint: Option<&SymbolicProofCheckpoint>,
        work_limit: u64,
    ) -> Result<SymbolicProofRunDisposition, SymbolicProofBackendError>;
}

/// Opt-in backend SPI for canonical, bounded-retention symbolic proof streams.
///
/// Implementing [`SymbolicDomainProofBackend`] alone remains sufficient for
/// eager callers. Streaming proof checking requires this separate capability
/// and deliberately provides no eager `Vec` fallback.
pub trait StreamingSymbolicDomainProofBackend: SymbolicDomainProofBackend {
    /// Executes a proof while forwarding every legal assignment exactly once
    /// in canonical assignment order.
    fn run_symbolic_proof_stream(
        &self,
        request: &ValidatedSymbolicCpRequest,
        checkpoint: Option<&SymbolicProofCheckpoint>,
        work_limit: u64,
        sink: &mut dyn FnMut(RawSymbolicAssignment) -> Result<(), SymbolicProofBackendError>,
    ) -> Result<SymbolicProofStreamRunDisposition, SymbolicProofBackendError>;
}

/// Typed backend failures that never become completion authority.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum SymbolicProofBackendError {
    /// Request is unsupported by the backend.
    #[error("symbolic proof request is unsupported: {message}")]
    Unsupported {
        /// Backend diagnostic.
        message: String,
    },
    /// Solver stopped without proving exhaustion.
    #[error("symbolic proof backend stopped without exhaustion")]
    Unknown,
    /// Checkpoint bytes or assignment prefix are corrupt.
    #[error("symbolic proof checkpoint is corrupt")]
    CorruptCheckpoint,
    /// Checkpoint belongs to another request, backend, or checker.
    #[error("symbolic proof checkpoint is stale or foreign")]
    StaleCheckpoint,
    /// Backend emitted an invalid assignment or score.
    #[error("symbolic proof backend emitted invalid evidence")]
    InvalidEvidence,
}
