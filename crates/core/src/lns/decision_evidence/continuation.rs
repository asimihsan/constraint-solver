// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Opaque hash-chain commitments for resumable predecision evidence.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use thiserror::Error;

use super::{DecisionRecordOrdinal, SearchStateVisitIdentity};
use crate::TreeReplayCheckpoint;

#[cfg(test)]
#[path = "continuation/tests.rs"]
mod tests;

/// Wire version for [`PredecisionContinuationCommitment`].
pub const PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION: u32 = 1;

const CHECKPOINT_DOMAIN: &[u8] = b"constraint-solver/predecision-checkpoint-bytes/v1";
const PREFIX_DOMAIN: &[u8] = b"constraint-solver/predecision-prefix-bytes/v1";
const COMMITMENT_DOMAIN: &[u8] = b"constraint-solver/predecision-continuation/v1";

/// Domain-separated SHA-256 commitment digest.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PredecisionContinuationDigest([u8; 32]);

impl PredecisionContinuationDigest {
    /// Returns the exact digest bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Run and branch coordinates bound by one continuation commitment.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionContinuationIdentity {
    /// Caller-owned evidence run.
    pub run_id: String,
    /// Branch-local identity.
    pub branch_id: String,
    /// Canonical parent record when this is a child branch.
    pub parent_event_ordinal: Option<DecisionRecordOrdinal>,
    /// Searchable state at the continuation boundary.
    pub current_visit: SearchStateVisitIdentity,
}

/// Caller-owned coordinates used to construct one immutable commitment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PredecisionContinuationInput {
    /// Run and branch coordinates.
    pub identity: PredecisionContinuationIdentity,
    /// Hash-chain generation; genesis is zero.
    pub generation: u64,
    /// Prior trusted commitment; absent only at genesis.
    pub predecessor: Option<PredecisionContinuationDigest>,
    /// First observer ordinal available to a future checked recorder.
    pub next_observer_ordinal: u64,
    /// First decision-record ordinal available to a future checked recorder.
    pub next_record_ordinal: DecisionRecordOrdinal,
}

/// Opaque value binding checkpoint bytes, prefix bytes, and continuation coordinates.
///
/// This is a hash commitment, not a keyed authenticator. It does not establish
/// prefix canonicity or checkpoint/run correspondence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionContinuationCommitment {
    schema_version: u32,
    identity: PredecisionContinuationIdentity,
    generation: u64,
    predecessor: Option<PredecisionContinuationDigest>,
    checkpoint_digest: PredecisionContinuationDigest,
    prefix_digest: PredecisionContinuationDigest,
    prefix_byte_length: u64,
    next_observer_ordinal: u64,
    next_record_ordinal: DecisionRecordOrdinal,
}

#[derive(Deserialize)]
struct PredecisionContinuationWire {
    schema_version: u32,
    identity: PredecisionContinuationIdentity,
    generation: u64,
    predecessor: Option<PredecisionContinuationDigest>,
    checkpoint_digest: PredecisionContinuationDigest,
    prefix_digest: PredecisionContinuationDigest,
    prefix_byte_length: u64,
    next_observer_ordinal: u64,
    next_record_ordinal: DecisionRecordOrdinal,
}

impl PredecisionContinuationCommitment {
    /// Binds a decoded replay checkpoint and caller-supplied opaque prefix bytes.
    pub fn new(
        checkpoint: &TreeReplayCheckpoint,
        prefix_bytes: &[u8],
        input: PredecisionContinuationInput,
    ) -> Result<Self, PredecisionContinuationError> {
        let checkpoint_bytes = checkpoint.encode().map_err(|error| {
            PredecisionContinuationError::CheckpointEncoding {
                message: error.to_string(),
            }
        })?;
        Self::from_materials(&checkpoint_bytes, prefix_bytes, input)
    }

    /// Decodes version-first and verifies the exact bound checkpoint and prefix bytes.
    pub fn from_json(
        encoded: &[u8],
        checkpoint: &TreeReplayCheckpoint,
        prefix_bytes: &[u8],
    ) -> Result<Self, PredecisionContinuationError> {
        let checkpoint_bytes = checkpoint.encode().map_err(|error| {
            PredecisionContinuationError::CheckpointEncoding {
                message: error.to_string(),
            }
        })?;
        Self::from_json_materials(encoded, &checkpoint_bytes, prefix_bytes)
    }

    fn from_json_materials(
        encoded: &[u8],
        checkpoint_bytes: &[u8],
        prefix_bytes: &[u8],
    ) -> Result<Self, PredecisionContinuationError> {
        let value: serde_json::Value = serde_json::from_slice(encoded).map_err(json_error)?;
        let actual = value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .and_then(|version| u32::try_from(version).ok())
            .ok_or(PredecisionContinuationError::MissingVersion)?;
        if actual != PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION {
            return Err(PredecisionContinuationError::UnsupportedVersion {
                expected: PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION,
                actual,
            });
        }
        let wire: PredecisionContinuationWire =
            serde_json::from_value(value).map_err(json_error)?;
        let commitment = Self {
            schema_version: wire.schema_version,
            identity: wire.identity,
            generation: wire.generation,
            predecessor: wire.predecessor,
            checkpoint_digest: wire.checkpoint_digest,
            prefix_digest: wire.prefix_digest,
            prefix_byte_length: wire.prefix_byte_length,
            next_observer_ordinal: wire.next_observer_ordinal,
            next_record_ordinal: wire.next_record_ordinal,
        };
        commitment.validate_structure()?;
        commitment.verify_materials(checkpoint_bytes, prefix_bytes)?;
        Ok(commitment)
    }

    /// Returns deterministic JSON bytes for this versioned commitment.
    pub fn to_json(&self) -> Result<Vec<u8>, PredecisionContinuationError> {
        serde_json::to_vec(self).map_err(json_error)
    }

    /// Returns the domain-separated digest used by a trusted external head.
    pub fn digest(&self) -> Result<PredecisionContinuationDigest, PredecisionContinuationError> {
        Ok(digest(COMMITMENT_DOMAIN, &self.to_json()?))
    }

    /// Returns the bound continuation coordinates.
    #[must_use]
    pub const fn identity(&self) -> &PredecisionContinuationIdentity {
        &self.identity
    }

    /// Returns the hash-chain generation.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns the expected predecessor commitment.
    #[must_use]
    pub const fn predecessor(&self) -> Option<PredecisionContinuationDigest> {
        self.predecessor
    }

    /// Returns the bound checkpoint-byte digest.
    #[must_use]
    pub const fn checkpoint_digest(&self) -> PredecisionContinuationDigest {
        self.checkpoint_digest
    }

    /// Returns the bound opaque-prefix digest.
    #[must_use]
    pub const fn prefix_digest(&self) -> PredecisionContinuationDigest {
        self.prefix_digest
    }

    /// Returns the exact bound opaque-prefix byte length.
    #[must_use]
    pub const fn prefix_byte_length(&self) -> u64 {
        self.prefix_byte_length
    }

    /// Returns the next caller-claimed observer ordinal.
    #[must_use]
    pub const fn next_observer_ordinal(&self) -> u64 {
        self.next_observer_ordinal
    }

    /// Returns the next caller-claimed decision-record ordinal.
    #[must_use]
    pub const fn next_record_ordinal(&self) -> DecisionRecordOrdinal {
        self.next_record_ordinal
    }

    fn from_materials(
        checkpoint_bytes: &[u8],
        prefix_bytes: &[u8],
        input: PredecisionContinuationInput,
    ) -> Result<Self, PredecisionContinuationError> {
        let prefix_byte_length = u64::try_from(prefix_bytes.len())
            .map_err(|_error| PredecisionContinuationError::PrefixLengthOverflow)?;
        let commitment = Self {
            schema_version: PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION,
            identity: input.identity,
            generation: input.generation,
            predecessor: input.predecessor,
            checkpoint_digest: digest(CHECKPOINT_DOMAIN, checkpoint_bytes),
            prefix_digest: digest(PREFIX_DOMAIN, prefix_bytes),
            prefix_byte_length,
            next_observer_ordinal: input.next_observer_ordinal,
            next_record_ordinal: input.next_record_ordinal,
        };
        commitment.validate_structure()?;
        Ok(commitment)
    }

    fn validate_structure(&self) -> Result<(), PredecisionContinuationError> {
        if self.schema_version != PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION {
            return Err(PredecisionContinuationError::UnsupportedVersion {
                expected: PREDECISION_CONTINUATION_COMMITMENT_SCHEMA_VERSION,
                actual: self.schema_version,
            });
        }
        if self.identity.run_id.trim().is_empty() || self.identity.branch_id.trim().is_empty() {
            return Err(PredecisionContinuationError::EmptyIdentity);
        }
        if self.identity.current_visit.run_id != self.identity.run_id {
            return Err(PredecisionContinuationError::RunMismatch);
        }
        if self
            .identity
            .parent_event_ordinal
            .is_some_and(|parent| parent >= self.next_record_ordinal)
        {
            return Err(PredecisionContinuationError::InvalidParentOrdinal);
        }
        if self.checkpoint_digest.0 == [0; 32] || self.prefix_digest.0 == [0; 32] {
            return Err(PredecisionContinuationError::ZeroDigest);
        }
        if self.next_observer_ordinal == u64::MAX || self.next_record_ordinal.0 == u64::MAX {
            return Err(PredecisionContinuationError::OrdinalOverflow);
        }
        match (self.generation, self.predecessor) {
            (0, None) => Ok(()),
            (0, Some(_)) | (_, None) => Err(PredecisionContinuationError::InvalidHashChain),
            (_, Some(digest)) if digest.0 == [0; 32] => {
                Err(PredecisionContinuationError::ZeroDigest)
            }
            (_, Some(_)) => Ok(()),
        }
    }

    fn verify_materials(
        &self,
        checkpoint_bytes: &[u8],
        prefix_bytes: &[u8],
    ) -> Result<(), PredecisionContinuationError> {
        let prefix_byte_length = u64::try_from(prefix_bytes.len())
            .map_err(|_error| PredecisionContinuationError::PrefixLengthOverflow)?;
        if self.checkpoint_digest != digest(CHECKPOINT_DOMAIN, checkpoint_bytes) {
            return Err(PredecisionContinuationError::CheckpointSubstitution);
        }
        if self.prefix_byte_length != prefix_byte_length
            || self.prefix_digest != digest(PREFIX_DOMAIN, prefix_bytes)
        {
            return Err(PredecisionContinuationError::PrefixSubstitution);
        }
        Ok(())
    }
}

/// Caller-trusted in-process compare-and-swap head.
pub struct PredecisionContinuationHead {
    current: PredecisionContinuationCommitment,
    claimed: bool,
    token: Arc<()>,
}

impl PredecisionContinuationHead {
    /// Trusts one externally established commitment as the local head.
    #[must_use]
    pub fn new(current: PredecisionContinuationCommitment) -> Self {
        Self {
            current,
            claimed: false,
            token: Arc::new(()),
        }
    }

    /// Returns the current trusted commitment.
    #[must_use]
    pub const fn current(&self) -> &PredecisionContinuationCommitment {
        &self.current
    }

    /// Claims this exact head once until the permit is committed or cancelled.
    pub fn claim(
        &mut self,
        expected: PredecisionContinuationDigest,
    ) -> Result<PredecisionContinuationPermit, PredecisionContinuationError> {
        if self.claimed {
            return Err(PredecisionContinuationError::DuplicateClaim);
        }
        if self.current.digest()? != expected {
            return Err(PredecisionContinuationError::WrongHead);
        }
        self.claimed = true;
        Ok(PredecisionContinuationPermit {
            expected,
            token: Arc::clone(&self.token),
        })
    }

    /// Atomically advances the local head through one valid permit.
    pub fn commit(
        &mut self,
        permit: PredecisionContinuationPermit,
        successor: PredecisionContinuationCommitment,
    ) -> Result<(), PredecisionContinuationError> {
        self.validate_permit(&permit)?;
        if let Err(error) = validate_successor(&self.current, &successor) {
            self.claimed = false;
            return Err(error);
        }
        self.current = successor;
        self.claimed = false;
        Ok(())
    }

    /// Releases a valid unused permit without advancing the head.
    pub fn cancel(
        &mut self,
        permit: PredecisionContinuationPermit,
    ) -> Result<(), PredecisionContinuationError> {
        self.validate_permit(&permit)?;
        self.claimed = false;
        Ok(())
    }

    fn validate_permit(
        &self,
        permit: &PredecisionContinuationPermit,
    ) -> Result<(), PredecisionContinuationError> {
        if !self.claimed
            || !Arc::ptr_eq(&self.token, &permit.token)
            || self.current.digest()? != permit.expected
        {
            return Err(PredecisionContinuationError::WrongPermit);
        }
        Ok(())
    }
}

/// Single-use capability returned by [`PredecisionContinuationHead::claim`].
pub struct PredecisionContinuationPermit {
    expected: PredecisionContinuationDigest,
    token: Arc<()>,
}

fn validate_successor(
    current: &PredecisionContinuationCommitment,
    successor: &PredecisionContinuationCommitment,
) -> Result<(), PredecisionContinuationError> {
    let expected_generation = current
        .generation
        .checked_add(1)
        .ok_or(PredecisionContinuationError::GenerationOverflow)?;
    if successor.generation != expected_generation
        || successor.predecessor != Some(current.digest()?)
        || successor.identity.run_id != current.identity.run_id
    {
        return Err(PredecisionContinuationError::InvalidSuccessor);
    }
    if successor.next_observer_ordinal < current.next_observer_ordinal
        || successor.next_record_ordinal < current.next_record_ordinal
        || successor.prefix_byte_length < current.prefix_byte_length
    {
        return Err(PredecisionContinuationError::OrdinalRollback);
    }
    Ok(())
}

fn digest(domain: &[u8], bytes: &[u8]) -> PredecisionContinuationDigest {
    let mut hasher = Sha256::new();
    hasher.update(domain);
    hasher.update([0]);
    hasher.update(bytes);
    PredecisionContinuationDigest(hasher.finalize().into())
}

fn json_error(error: serde_json::Error) -> PredecisionContinuationError {
    PredecisionContinuationError::InvalidJson {
        message: error.to_string(),
    }
}

/// Fail-closed continuation commitment and local-head errors.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum PredecisionContinuationError {
    /// The envelope has no version field.
    #[error("predecision continuation is missing schema_version")]
    MissingVersion,
    /// Only the exact current schema is accepted.
    #[error("unsupported predecision continuation version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Supported version.
        expected: u32,
        /// Supplied version.
        actual: u32,
    },
    /// JSON could not be decoded or encoded.
    #[error("invalid predecision continuation JSON: {message}")]
    InvalidJson {
        /// Serialization diagnostic.
        message: String,
    },
    /// The decoded checkpoint could not reproduce its authenticated encoding.
    #[error("failed to encode authenticated tree checkpoint: {message}")]
    CheckpointEncoding {
        /// Checkpoint diagnostic.
        message: String,
    },
    /// A required run or branch identity is empty.
    #[error("predecision continuation identity is empty")]
    EmptyIdentity,
    /// The current visit belongs to another run.
    #[error("predecision continuation visit belongs to another run")]
    RunMismatch,
    /// A parent record is not earlier than the next record.
    #[error("predecision continuation parent ordinal is not in its prior prefix")]
    InvalidParentOrdinal,
    /// A cryptographic digest is the all-zero sentinel.
    #[error("predecision continuation contains a zero digest")]
    ZeroDigest,
    /// A next ordinal has no representable successor.
    #[error("predecision continuation next ordinal is exhausted")]
    OrdinalOverflow,
    /// Prefix length cannot be represented in the wire schema.
    #[error("predecision continuation prefix length overflow")]
    PrefixLengthOverflow,
    /// Genesis or successor predecessor shape is invalid.
    #[error("predecision continuation hash-chain shape is invalid")]
    InvalidHashChain,
    /// The supplied checkpoint bytes differ from the committed bytes.
    #[error("predecision continuation checkpoint substitution")]
    CheckpointSubstitution,
    /// The supplied opaque prefix differs from the committed bytes.
    #[error("predecision continuation prefix substitution")]
    PrefixSubstitution,
    /// The trusted head has already issued a live permit.
    #[error("predecision continuation head is already claimed")]
    DuplicateClaim,
    /// The caller's expected digest is not the trusted head.
    #[error("predecision continuation expected head does not match")]
    WrongHead,
    /// The permit belongs to another head or no longer names its current value.
    #[error("predecision continuation permit does not match this head")]
    WrongPermit,
    /// Generation arithmetic cannot produce a successor.
    #[error("predecision continuation generation overflow")]
    GenerationOverflow,
    /// The candidate does not directly extend the current trusted head.
    #[error("predecision continuation is not a direct successor")]
    InvalidSuccessor,
    /// A successor moved an ordinal or prefix boundary backwards.
    #[error("predecision continuation ordinal or prefix rollback")]
    OrdinalRollback,
}
