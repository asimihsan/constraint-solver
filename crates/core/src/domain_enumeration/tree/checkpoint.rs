// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Opaque keyed generic enumeration/proof/tree checkpoints.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{TreeIdentityError, TreeNodeIdentity};
use crate::domain_enumeration::{CertificateDigest, CheckpointAuthority};

/// Checkpoint at an exact next canonical occurrence or proof step.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EnumerationCheckpoint {
    node_identity: TreeNodeIdentity,
    next_work_identity: String,
    completed_work: u64,
    frontier_identity: String,
    proof_session_identity: String,
    prior_output_digest: CertificateDigest,
    key_identity: String,
    mac: [u8; 32],
}

#[derive(Deserialize)]
struct CheckpointWire {
    node_identity: TreeNodeIdentity,
    next_work_identity: String,
    completed_work: u64,
    frontier_identity: String,
    proof_session_identity: String,
    prior_output_digest: CertificateDigest,
    key_identity: String,
    mac: [u8; 32],
}

/// Checkpoint validation failures are separate from semantic terminal outcomes.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum CheckpointValidationError {
    /// Required checkpoint identity is empty.
    #[error("checkpoint identity `{field}` is empty")]
    EmptyIdentity {
        /// Identity field name.
        field: &'static str,
    },
    /// Node identity failed validation.
    #[error("tree node identity is invalid: {message}")]
    InvalidNodeIdentity {
        /// Underlying identity diagnostic.
        message: String,
    },
    /// Resume request does not name the exact same boundary.
    #[error("checkpoint identity does not match the requested resume boundary")]
    IdentityMismatch,
    /// Prior output digest is missing.
    #[error("checkpoint prior output digest is invalid")]
    InvalidOutputDigest,
    /// Checkpoint MAC is invalid.
    #[error("checkpoint MAC is invalid")]
    InvalidMac,
    /// Checkpoint encoding failed.
    #[error("checkpoint serialization failed: {message}")]
    Serialization {
        /// Serialization diagnostic.
        message: String,
    },
}

impl EnumerationCheckpoint {
    /// Seals an exact generic occurrence/proof/tree resume boundary.
    pub fn new(
        authority: &CheckpointAuthority,
        node_identity: TreeNodeIdentity,
        next_work_identity_input: impl Into<String>,
        completed_work: u64,
        frontier_identity_input: impl Into<String>,
        prior_output_digest: CertificateDigest,
    ) -> Result<Self, CheckpointValidationError> {
        let next_work_identity = next_work_identity_input.into();
        let frontier_identity = frontier_identity_input.into();
        let proof_session_identity = node_identity.proof_session_identity.clone();
        validate_identities(&next_work_identity, &frontier_identity)?;
        node_identity.digest().map_err(invalid_node_identity)?;
        if prior_output_digest.is_zero() {
            return Err(CheckpointValidationError::InvalidOutputDigest);
        }
        let mut checkpoint = Self {
            node_identity,
            next_work_identity,
            completed_work,
            frontier_identity,
            proof_session_identity,
            prior_output_digest,
            key_identity: authority.key_identity().to_owned(),
            mac: [0; 32],
        };
        checkpoint.mac = checkpoint.expected_mac(authority)?;
        Ok(checkpoint)
    }

    /// Encodes the private authenticated wire representation.
    pub fn encode(&self) -> Result<Vec<u8>, CheckpointValidationError> {
        serde_json::to_vec(self).map_err(serialization_error)
    }

    /// Decodes and authenticates a private wire representation.
    pub fn decode(
        encoded: &[u8],
        authority: &CheckpointAuthority,
    ) -> Result<Self, CheckpointValidationError> {
        let wire: CheckpointWire = serde_json::from_slice(encoded).map_err(serialization_error)?;
        let checkpoint = Self {
            node_identity: wire.node_identity,
            next_work_identity: wire.next_work_identity,
            completed_work: wire.completed_work,
            frontier_identity: wire.frontier_identity,
            proof_session_identity: wire.proof_session_identity,
            prior_output_digest: wire.prior_output_digest,
            key_identity: wire.key_identity,
            mac: wire.mac,
        };
        if checkpoint.key_identity != authority.key_identity()
            || checkpoint.mac != checkpoint.expected_mac(authority)?
        {
            return Err(CheckpointValidationError::InvalidMac);
        }
        Ok(checkpoint)
    }

    /// Authenticates the exact resume boundary before invoking resume work.
    pub fn resume_with<T>(
        &self,
        authority: &CheckpointAuthority,
        expected: (&TreeNodeIdentity, &str, u64, &str),
        resume: impl FnOnce() -> T,
    ) -> Result<T, CheckpointValidationError> {
        self.validate_resume(authority, expected.0, expected.1, expected.2, expected.3)?;
        Ok(resume())
    }

    /// Validates the exact node, cursor, completed work, frontier, and proof session.
    pub fn validate_resume(
        &self,
        authority: &CheckpointAuthority,
        expected_node: &TreeNodeIdentity,
        expected_next_work: &str,
        expected_completed_work: u64,
        expected_frontier: &str,
    ) -> Result<(), CheckpointValidationError> {
        validate_identities(&self.next_work_identity, &self.frontier_identity)?;
        if self.prior_output_digest.is_zero() {
            return Err(CheckpointValidationError::InvalidOutputDigest);
        }
        let checkpoint_digest = self.node_identity.digest().map_err(invalid_node_identity)?;
        let expected_digest = expected_node.digest().map_err(invalid_node_identity)?;
        if checkpoint_digest != expected_digest
            || self.next_work_identity != expected_next_work
            || self.completed_work != expected_completed_work
            || self.frontier_identity != expected_frontier
            || self.proof_session_identity != expected_node.proof_session_identity
            || self.key_identity != authority.key_identity()
        {
            return Err(CheckpointValidationError::IdentityMismatch);
        }
        if self.mac != self.expected_mac(authority)? {
            return Err(CheckpointValidationError::InvalidMac);
        }
        Ok(())
    }

    fn expected_mac(
        &self,
        authority: &CheckpointAuthority,
    ) -> Result<[u8; 32], CheckpointValidationError> {
        authority
            .mac(
                b"constraint-solver/generic-checkpoint-mac/v1",
                &(
                    &self.node_identity,
                    self.next_work_identity.as_str(),
                    self.completed_work,
                    self.frontier_identity.as_str(),
                    self.proof_session_identity.as_str(),
                    &self.prior_output_digest,
                    self.key_identity.as_str(),
                ),
            )
            .map_err(|error| CheckpointValidationError::Serialization {
                message: error.to_string(),
            })
    }
}

fn validate_identities(
    next_work_identity: &str,
    frontier_identity: &str,
) -> Result<(), CheckpointValidationError> {
    for (field, value) in [
        ("next_work_identity", next_work_identity),
        ("frontier_identity", frontier_identity),
    ] {
        if value.trim().is_empty() {
            return Err(CheckpointValidationError::EmptyIdentity { field });
        }
    }
    Ok(())
}

fn invalid_node_identity(error: TreeIdentityError) -> CheckpointValidationError {
    CheckpointValidationError::InvalidNodeIdentity {
        message: error.to_string(),
    }
}

fn serialization_error(error: serde_json::Error) -> CheckpointValidationError {
    CheckpointValidationError::Serialization {
        message: error.to_string(),
    }
}
