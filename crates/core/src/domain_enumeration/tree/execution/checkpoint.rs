// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Private authenticated tree replay checkpoint wire format.

use serde::{Deserialize, Serialize};

use super::{digest_serialized, replay_error};
use crate::domain_enumeration::tree::{
    DeterministicTreeNodeProjection, TreeProofCursor, TreeRunIdentity,
};
use crate::domain_enumeration::{
    CertificateDigest, CheckpointAuthority, FiniteTreeDepth, TreeExpansionError, TreePath,
};

/// Opaque authenticated replay checkpoint; it contains no adapter state.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TreeReplayCheckpoint {
    run_digest: [u8; 32],
    root_digest: [u8; 32],
    requested_depth: FiniteTreeDepth,
    work_policy_identity: String,
    frontier: Vec<TreePath>,
    finalizing: bool,
    completed_nodes: Vec<DeterministicTreeNodeProjection>,
    current_proof_cursor: Option<TreeProofCursor>,
    minimum_next_work: u64,
    completed_work: u64,
    completed_prefix_digest: CertificateDigest,
    key_identity: String,
    mac: [u8; 32],
}

#[derive(Deserialize)]
struct TreeCheckpointWire {
    run_digest: [u8; 32],
    root_digest: [u8; 32],
    requested_depth: FiniteTreeDepth,
    work_policy_identity: String,
    frontier: Vec<TreePath>,
    finalizing: bool,
    completed_nodes: Vec<DeterministicTreeNodeProjection>,
    current_proof_cursor: Option<TreeProofCursor>,
    minimum_next_work: u64,
    completed_work: u64,
    completed_prefix_digest: CertificateDigest,
    key_identity: String,
    mac: [u8; 32],
}

impl TreeReplayCheckpoint {
    #[expect(clippy::too_many_arguments, reason = "authenticated checkpoint schema")]
    pub(super) fn seal(
        run: &TreeRunIdentity,
        authority: &CheckpointAuthority,
        frontier: Vec<TreePath>,
        finalizing: bool,
        completed_nodes: Vec<DeterministicTreeNodeProjection>,
        current_proof_cursor: Option<TreeProofCursor>,
        minimum_next_work: u64,
        completed_work: u64,
    ) -> Result<Self, TreeExpansionError> {
        if let Some(cursor) = &current_proof_cursor {
            cursor.validate()?;
        }
        validate_phase(finalizing, &frontier, current_proof_cursor.as_ref())?;
        if minimum_next_work == 0 {
            return Err(replay_error("minimum next work must be positive"));
        }
        let mut checkpoint = Self {
            run_digest: run.digest()?,
            root_digest: run
                .root_identity()
                .digest()
                .map_err(|error| replay_error(&error.to_string()))?
                .0,
            requested_depth: run.requested_depth(),
            work_policy_identity: run.work_policy_identity().to_owned(),
            frontier,
            finalizing,
            completed_prefix_digest: prefix_digest(&completed_nodes)?,
            completed_nodes,
            current_proof_cursor,
            minimum_next_work,
            completed_work,
            key_identity: authority.key_identity().to_owned(),
            mac: [0; 32],
        };
        checkpoint.mac = checkpoint.expected_mac(authority)?;
        Ok(checkpoint)
    }

    /// Returns authenticated wire bytes.
    pub fn encode(&self) -> Result<Vec<u8>, TreeExpansionError> {
        serde_json::to_vec(self).map_err(|error| replay_error(&error.to_string()))
    }

    /// Decodes and authenticates a checkpoint without constructing authority.
    pub fn decode(
        encoded: &[u8],
        authority: &CheckpointAuthority,
    ) -> Result<Self, TreeExpansionError> {
        let wire: TreeCheckpointWire =
            serde_json::from_slice(encoded).map_err(|error| replay_error(&error.to_string()))?;
        let checkpoint = Self {
            run_digest: wire.run_digest,
            root_digest: wire.root_digest,
            requested_depth: wire.requested_depth,
            work_policy_identity: wire.work_policy_identity,
            frontier: wire.frontier,
            finalizing: wire.finalizing,
            completed_nodes: wire.completed_nodes,
            current_proof_cursor: wire.current_proof_cursor,
            minimum_next_work: wire.minimum_next_work,
            completed_work: wire.completed_work,
            completed_prefix_digest: wire.completed_prefix_digest,
            key_identity: wire.key_identity,
            mac: wire.mac,
        };
        checkpoint.validate_mac(authority)?;
        Ok(checkpoint)
    }

    /// Returns the total bounded proof work completed.
    #[must_use]
    pub const fn completed_work(&self) -> u64 {
        self.completed_work
    }

    /// Returns the minimum slice that can make progress from this boundary.
    #[must_use]
    pub const fn minimum_next_work(&self) -> u64 {
        self.minimum_next_work
    }

    /// Returns the ordered canonical frontier.
    #[must_use]
    pub fn frontier(&self) -> &[TreePath] {
        &self.frontier
    }

    /// Returns an in-node proof cursor when paused within a node.
    #[must_use]
    pub const fn current_proof_cursor(&self) -> Option<&TreeProofCursor> {
        self.current_proof_cursor.as_ref()
    }

    pub(super) const fn run_digest(&self) -> [u8; 32] {
        self.run_digest
    }

    pub(super) const fn root_digest(&self) -> [u8; 32] {
        self.root_digest
    }

    pub(super) const fn requested_depth(&self) -> FiniteTreeDepth {
        self.requested_depth
    }

    pub(super) fn work_policy_identity(&self) -> &str {
        &self.work_policy_identity
    }

    pub(super) fn completed_nodes(&self) -> &[DeterministicTreeNodeProjection] {
        &self.completed_nodes
    }

    pub(super) fn validate_mac(
        &self,
        authority: &CheckpointAuthority,
    ) -> Result<(), TreeExpansionError> {
        if self.key_identity != authority.key_identity()
            || self.mac != self.expected_mac(authority)?
            || self.completed_prefix_digest != prefix_digest(&self.completed_nodes)?
        {
            return Err(replay_error(
                "checkpoint authentication or prefix validation failed",
            ));
        }
        validate_phase(
            self.finalizing,
            &self.frontier,
            self.current_proof_cursor.as_ref(),
        )?;
        if let Some(cursor) = &self.current_proof_cursor {
            cursor.validate()?;
        }
        if self.minimum_next_work == 0 {
            return Err(replay_error("minimum next work must be positive"));
        }
        Ok(())
    }

    fn expected_mac(
        &self,
        authority: &CheckpointAuthority,
    ) -> Result<[u8; 32], TreeExpansionError> {
        authority
            .mac(
                b"constraint-solver/tree-replay-checkpoint/v1",
                &(
                    self.run_digest,
                    self.root_digest,
                    self.requested_depth,
                    self.work_policy_identity.as_str(),
                    &self.frontier,
                    self.finalizing,
                    &self.completed_nodes,
                    &self.current_proof_cursor,
                    self.minimum_next_work,
                    self.completed_work,
                    &self.completed_prefix_digest,
                    self.key_identity.as_str(),
                ),
            )
            .map_err(|error| replay_error(&error.to_string()))
    }
}

fn validate_phase(
    finalizing: bool,
    frontier: &[TreePath],
    current_proof_cursor: Option<&TreeProofCursor>,
) -> Result<(), TreeExpansionError> {
    match (
        finalizing,
        frontier.is_empty(),
        current_proof_cursor.is_none(),
    ) {
        (true, true, true) | (false, false, _) => Ok(()),
        _ => Err(replay_error(
            "checkpoint phase is inconsistent with its frontier or proof cursor",
        )),
    }
}

fn prefix_digest(
    nodes: &[DeterministicTreeNodeProjection],
) -> Result<CertificateDigest, TreeExpansionError> {
    digest_serialized(b"constraint-solver/tree-completed-prefix/v1", &nodes)
        .map(CertificateDigest::new)
}
