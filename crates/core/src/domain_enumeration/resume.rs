// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Opaque authenticated pause/resume for finite explicit enumeration.

use blake3::Hasher;
use serde::ser::{SerializeSeq as _, Serializer as _};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::certificate::CertificateDigest;
use super::enumerator::{
    DomainScope, FiniteAccumulator, FiniteEnumerationFailure, FiniteEnumerationOutcome,
    FiniteOccurrenceDecision,
};
use super::oracle::{OracleContextError, OracleValidationContext};

/// Same-run identity for one explicit source and validated oracle context.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EnumerationRunIdentity {
    context_digest: [u8; 32],
    source_identity: String,
    source_digest: [u8; 32],
    declared_cardinality: u64,
    scope: DomainScope,
}

impl EnumerationRunIdentity {
    /// Binds every canonical source member and its exact cardinality to a context.
    pub fn new<M>(
        context: &OracleValidationContext,
        scope: DomainScope,
        source_identity_input: impl Into<String>,
        members: &[M],
        mut member_identity: impl FnMut(&M) -> Vec<u8>,
    ) -> Result<Self, ResumeError> {
        let source_identity = source_identity_input.into();
        if source_identity.trim().is_empty() {
            return Err(ResumeError::EmptySourceIdentity);
        }
        let declared_cardinality =
            u64::try_from(members.len()).map_err(|_error| ResumeError::ArithmeticOverflow)?;
        Ok(Self {
            context_digest: *context.digest()?.as_bytes(),
            source_identity,
            source_digest: digest_members(members, &mut member_identity)?,
            declared_cardinality,
            scope,
        })
    }

    pub(super) fn digest(&self) -> Result<[u8; 32], ResumeError> {
        digest_serialized(b"constraint-solver/enumeration-run/v1", self)
    }

    pub(super) const fn declared_cardinality(&self) -> u64 {
        self.declared_cardinality
    }

    pub(super) const fn scope(&self) -> &DomainScope {
        &self.scope
    }
}

/// Solver-owned authority used to authenticate persisted checkpoints.
#[derive(Clone)]
pub struct CheckpointAuthority {
    key_identity: String,
    key: [u8; 32],
}

impl std::fmt::Debug for CheckpointAuthority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckpointAuthority")
            .field("key_identity", &self.key_identity)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl CheckpointAuthority {
    /// Creates a keyed checkpoint authority. Empty identities and zero keys fail closed.
    pub fn new(key_identity_input: impl Into<String>, key: [u8; 32]) -> Result<Self, ResumeError> {
        let key_identity = key_identity_input.into();
        if key_identity.trim().is_empty() || key.iter().all(|byte| *byte == 0) {
            return Err(ResumeError::InvalidCheckpointAuthority);
        }
        Ok(Self { key_identity, key })
    }

    pub(super) fn key_identity(&self) -> &str {
        &self.key_identity
    }

    pub(super) fn mac(
        &self,
        domain: &[u8],
        value: &impl Serialize,
    ) -> Result<[u8; 32], ResumeError> {
        digest_serialized_keyed(&self.key, domain, value)
    }
}

/// Result of bounded deterministic explicit work.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FiniteRunDisposition {
    /// Every member completed.
    Complete(FiniteEnumerationOutcome),
    /// Exact next member is sealed for resume.
    Paused(FiniteEnumerationCheckpoint),
}

/// Opaque authenticated finite-enumeration checkpoint.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FiniteEnumerationCheckpoint {
    run_digest: [u8; 32],
    key_identity: String,
    next_index: u64,
    prior_decisions: Vec<FiniteOccurrenceDecision>,
    occurrence_prefix_digest: CertificateDigest,
    mac: [u8; 32],
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct CheckpointWire {
    run_digest: [u8; 32],
    key_identity: String,
    next_index: u64,
    prior_decisions: Vec<FiniteOccurrenceDecision>,
    occurrence_prefix_digest: CertificateDigest,
    mac: [u8; 32],
}

impl FiniteEnumerationCheckpoint {
    /// Returns the exact next canonical occurrence ordinal.
    #[must_use]
    pub const fn next_index(&self) -> u64 {
        self.next_index
    }

    /// Encodes the sealed checkpoint.
    pub fn encode(&self) -> Result<Vec<u8>, ResumeError> {
        serde_json::to_vec(self).map_err(|error| ResumeError::Serialization {
            message: error.to_string(),
        })
    }

    /// Decodes and verifies the checkpoint MAC before exposing an opaque value.
    pub fn decode(encoded: &[u8], authority: &CheckpointAuthority) -> Result<Self, ResumeError> {
        let wire: CheckpointWire =
            serde_json::from_slice(encoded).map_err(|error| ResumeError::Serialization {
                message: error.to_string(),
            })?;
        let checkpoint = Self {
            run_digest: wire.run_digest,
            key_identity: wire.key_identity,
            next_index: wire.next_index,
            prior_decisions: wire.prior_decisions,
            occurrence_prefix_digest: wire.occurrence_prefix_digest,
            mac: wire.mac,
        };
        checkpoint.validate_mac(authority)?;
        Ok(checkpoint)
    }

    fn validate_mac(&self, authority: &CheckpointAuthority) -> Result<(), ResumeError> {
        if self.key_identity != authority.key_identity {
            return Err(ResumeError::StaleCheckpointAuthority);
        }
        let expected = checkpoint_mac(
            authority,
            &self.run_digest,
            self.next_index,
            &self.prior_decisions,
            &self.occurrence_prefix_digest,
        )?;
        if expected != self.mac {
            return Err(ResumeError::CorruptCheckpoint);
        }
        Ok(())
    }
}

/// Runs at most `work_limit` canonical occurrences and pauses when work remains.
///
/// ```ignore
/// let paused = run_finite_until(&run, &members, 100, member_identity, visit)?;
/// let checkpoint = paused.checkpoint().encode()?;
/// let resumed = resume_finite(&run, &members, &checkpoint, member_identity, visit)?;
/// ```
pub fn run_finite_until<M, I, F>(
    run: &EnumerationRunIdentity,
    authority: &CheckpointAuthority,
    members: &[M],
    work_limit: u64,
    mut member_identity: I,
    mut visit: F,
) -> Result<FiniteRunDisposition, ResumeError>
where
    I: FnMut(&M) -> Vec<u8>,
    F: FnMut(&M) -> Result<FiniteOccurrenceDecision, FiniteEnumerationFailure>,
{
    validate_source(run, members, &mut member_identity)?;
    let limit = usize::try_from(work_limit)
        .unwrap_or(usize::MAX)
        .min(members.len());
    let will_pause = limit != members.len();
    let mut prior_decisions = will_pause.then(|| Vec::with_capacity(limit));
    let mut accumulator = FiniteAccumulator::new(run.declared_cardinality);
    for member in members.iter().take(limit) {
        let decision = visit(member)?;
        accumulator.push(&decision)?;
        if let Some(decisions) = &mut prior_decisions {
            decisions.push(decision);
        }
    }
    if !will_pause {
        return Ok(FiniteRunDisposition::Complete(
            accumulator.finish(run.scope.clone())?,
        ));
    }
    let decisions = prior_decisions.ok_or(ResumeError::CorruptCheckpoint)?;
    let occurrence_prefix_digest = accumulator.digest();
    let run_digest = run.digest()?;
    let next_index = u64::try_from(limit).map_err(|_error| ResumeError::ArithmeticOverflow)?;
    let mac = checkpoint_mac(
        authority,
        &run_digest,
        next_index,
        &decisions,
        &occurrence_prefix_digest,
    )?;
    Ok(FiniteRunDisposition::Paused(FiniteEnumerationCheckpoint {
        run_digest,
        key_identity: authority.key_identity.clone(),
        next_index,
        prior_decisions: decisions,
        occurrence_prefix_digest,
        mac,
    }))
}

/// Resumes without invoking the visit callback for authenticated prior work.
pub fn resume_finite<M, I, F>(
    run: &EnumerationRunIdentity,
    authority: &CheckpointAuthority,
    members: &[M],
    checkpoint: &FiniteEnumerationCheckpoint,
    mut member_identity: I,
    mut visit: F,
) -> Result<FiniteEnumerationOutcome, ResumeError>
where
    I: FnMut(&M) -> Vec<u8>,
    F: FnMut(&M) -> Result<FiniteOccurrenceDecision, FiniteEnumerationFailure>,
{
    validate_source(run, members, &mut member_identity)?;
    checkpoint.validate_mac(authority)?;
    if checkpoint.run_digest != run.digest()? {
        return Err(ResumeError::StaleCheckpoint);
    }
    let next_index =
        usize::try_from(checkpoint.next_index).map_err(|_error| ResumeError::ArithmeticOverflow)?;
    if next_index > members.len() || checkpoint.prior_decisions.len() != next_index {
        return Err(ResumeError::CorruptCheckpoint);
    }
    let mut accumulator = FiniteAccumulator::new(run.declared_cardinality);
    for decision in &checkpoint.prior_decisions {
        accumulator.push(decision)?;
    }
    if accumulator.digest() != checkpoint.occurrence_prefix_digest {
        return Err(ResumeError::CorruptCheckpoint);
    }
    for member in members.iter().skip(next_index) {
        accumulator.push(&visit(member)?)?;
    }
    accumulator
        .finish(run.scope.clone())
        .map_err(ResumeError::from)
}

fn validate_source<M>(
    run: &EnumerationRunIdentity,
    members: &[M],
    member_identity: &mut impl FnMut(&M) -> Vec<u8>,
) -> Result<(), ResumeError> {
    if u64::try_from(members.len()).map_err(|_error| ResumeError::ArithmeticOverflow)?
        != run.declared_cardinality
    {
        return Err(ResumeError::CardinalityMismatch);
    }
    if digest_members(members, member_identity)? != run.source_digest {
        return Err(ResumeError::SourceMismatch);
    }
    Ok(())
}

fn digest_members<M>(
    members: &[M],
    member_identity: &mut impl FnMut(&M) -> Vec<u8>,
) -> Result<[u8; 32], ResumeError> {
    let mut hasher = Hasher::new();
    hasher.update(b"constraint-solver/source-members/v1");
    update_member_prefix_json(&mut hasher, members, member_identity)?;
    Ok(*hasher.finalize().as_bytes())
}

fn update_member_prefix_json<M>(
    hasher: &mut Hasher,
    members: &[M],
    member_identity: &mut impl FnMut(&M) -> Vec<u8>,
) -> Result<(), ResumeError> {
    let mut serializer = serde_json::Serializer::new(HasherWriter(hasher));
    let mut sequence = serializer
        .serialize_seq(Some(members.len()))
        .map_err(serialization_error)?;
    for member in members {
        sequence
            .serialize_element(&member_identity(member))
            .map_err(serialization_error)?;
    }
    sequence.end().map_err(serialization_error)?;
    Ok(())
}

fn checkpoint_mac(
    authority: &CheckpointAuthority,
    run_digest: &[u8; 32],
    next_index: u64,
    decisions: &[FiniteOccurrenceDecision],
    occurrence_prefix_digest: &CertificateDigest,
) -> Result<[u8; 32], ResumeError> {
    digest_serialized_keyed(
        &authority.key,
        b"constraint-solver/checkpoint-mac/v1",
        &(
            authority.key_identity.as_str(),
            run_digest,
            next_index,
            decisions,
            occurrence_prefix_digest,
        ),
    )
}

fn digest_serialized_keyed(
    key: &[u8; 32],
    domain: &[u8],
    value: &impl Serialize,
) -> Result<[u8; 32], ResumeError> {
    let mut hasher = Hasher::new_keyed(key);
    hasher.update(domain);
    serde_json::to_writer(HasherWriter(&mut hasher), value).map_err(serialization_error)?;
    Ok(*hasher.finalize().as_bytes())
}

fn digest_serialized(domain: &[u8], value: &impl Serialize) -> Result<[u8; 32], ResumeError> {
    let mut hasher = Hasher::new();
    hasher.update(domain);
    serde_json::to_writer(HasherWriter(&mut hasher), value).map_err(serialization_error)?;
    Ok(*hasher.finalize().as_bytes())
}

struct HasherWriter<'hasher>(&'hasher mut Hasher);

impl std::io::Write for HasherWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn serialization_error(error: serde_json::Error) -> ResumeError {
    ResumeError::Serialization {
        message: error.to_string(),
    }
}

/// Fail-closed resume validation errors.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum ResumeError {
    /// Source identity is empty.
    #[error("enumeration source identity is empty")]
    EmptySourceIdentity,
    /// Full canonical source members differ from the run identity.
    #[error("enumeration source content changed")]
    SourceMismatch,
    /// Caller supplied a different source cardinality.
    #[error("enumeration source cardinality changed")]
    CardinalityMismatch,
    /// Manifest/state/context or source identity changed.
    #[error("checkpoint belongs to a different run")]
    StaleCheckpoint,
    /// Checkpoint prefix, cursor, or seal is invalid.
    #[error("checkpoint is corrupt or unauthenticated")]
    CorruptCheckpoint,
    /// Checkpoint authority identity differs from the supplied authority.
    #[error("checkpoint belongs to a different checkpoint authority")]
    StaleCheckpointAuthority,
    /// Checkpoint authority identity or secret is invalid.
    #[error("checkpoint authority requires a non-empty identity and non-zero secret")]
    InvalidCheckpointAuthority,
    /// Fixed-width conversion overflowed.
    #[error("resume accounting overflowed")]
    ArithmeticOverflow,
    /// Context validation failed.
    #[error(transparent)]
    Context(#[from] OracleContextError),
    /// Enumeration failed.
    #[error(transparent)]
    Enumeration(#[from] FiniteEnumerationFailure),
    /// Canonical checkpoint serialization failed.
    #[error("checkpoint serialization failed: {message}")]
    Serialization {
        /// Serialization diagnostic.
        message: String,
    },
}
