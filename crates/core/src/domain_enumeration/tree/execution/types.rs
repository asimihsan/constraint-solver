// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Checked run identities, node cursors, and closed run dispositions.

use serde::{Deserialize, Serialize};

use super::{digest_serialized, replay_error};
use crate::domain_enumeration::tree::{DeterministicTreeExpansionReport, TreeReplayCheckpoint};
use crate::domain_enumeration::{
    CertifiedActionDomain, FiniteTreeDepth, TreeExpansionAdapter, TreeExpansionError,
    TreeExpansionReport, TreeNodeIdentity, TreePath,
};

const DEFAULT_CURSOR_IDENTITY: &str = "constraint-solver/default-node-domain/v1";

/// Opaque adapter-owned continuation for work inside one node proof.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TreeProofCursor {
    proof_system_identity: String,
    bytes: Vec<u8>,
}

impl TreeProofCursor {
    /// Creates a checked non-empty cursor.
    pub fn new(
        proof_system_identity_input: impl Into<String>,
        bytes: Vec<u8>,
    ) -> Result<Self, TreeExpansionError> {
        let proof_system_identity = proof_system_identity_input.into();
        validate_cursor_parts(&proof_system_identity, &bytes)?;
        Ok(Self {
            proof_system_identity,
            bytes,
        })
    }

    /// Returns the proof-system identity that must interpret this cursor.
    #[must_use]
    pub fn proof_system_identity(&self) -> &str {
        &self.proof_system_identity
    }

    /// Returns opaque continuation bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) fn default_pending() -> Self {
        Self {
            proof_system_identity: DEFAULT_CURSOR_IDENTITY.to_owned(),
            bytes: vec![0],
        }
    }

    pub(super) fn is_default_pending(&self) -> bool {
        self.proof_system_identity == DEFAULT_CURSOR_IDENTITY && self.bytes == [0]
    }

    pub(super) fn validate(&self) -> Result<(), TreeExpansionError> {
        validate_cursor_parts(&self.proof_system_identity, &self.bytes)
    }
}

fn validate_cursor_parts(
    proof_system_identity: &str,
    bytes: &[u8],
) -> Result<(), TreeExpansionError> {
    if proof_system_identity.trim().is_empty() || bytes.is_empty() {
        return Err(replay_error(
            "proof cursor identity and bytes must be non-empty",
        ));
    }
    Ok(())
}

/// Bounded work result for a single exact node domain.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TreeDomainRun<A> {
    /// The checked node domain is complete.
    Complete {
        /// Work units consumed by this call.
        work_used: u64,
        /// Exact checked domain and canonical actions.
        domain: Box<CertifiedActionDomain<A>>,
    },
    /// More work is required; this is not a semantic terminal.
    Paused {
        /// Work units consumed by this call.
        work_used: u64,
        /// Exact next proof step.
        cursor: TreeProofCursor,
    },
}

impl<A> TreeDomainRun<A> {
    /// Creates a complete bounded node result.
    #[must_use]
    pub fn complete(work_used: u64, domain: CertifiedActionDomain<A>) -> Self {
        Self::Complete {
            work_used,
            domain: Box::new(domain),
        }
    }

    /// Creates a paused node result after validating its cursor.
    pub fn paused(work_used: u64, cursor: TreeProofCursor) -> Result<Self, TreeExpansionError> {
        cursor.validate()?;
        Ok(Self::Paused { work_used, cursor })
    }

    pub(crate) fn default_actions<T: TreeExpansionAdapter<Action = A> + ?Sized>(
        adapter: &T,
        state: &mut T::State,
        context: &mut T::Context,
        cursor: Option<&TreeProofCursor>,
        work_limit: u64,
    ) -> Result<Self, String> {
        if cursor.is_some_and(|value| !value.is_default_pending()) {
            return Err("default node-domain runner rejected a foreign proof cursor".to_owned());
        }
        if work_limit == 0 {
            return Ok(Self::Paused {
                work_used: 0,
                cursor: TreeProofCursor::default_pending(),
            });
        }
        adapter
            .actions(state, context)
            .map(|domain| Self::Complete {
                work_used: 1,
                domain: Box::new(domain),
            })
    }
}

/// Stable binding for one immutable root and deterministic tree run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TreeRunIdentity {
    root_identity: TreeNodeIdentity,
    run_identity: String,
    requested_depth: FiniteTreeDepth,
    work_policy_identity: String,
}

impl TreeRunIdentity {
    /// Binds root authority, depth, and work policy.
    pub fn new(
        root_identity: TreeNodeIdentity,
        run_identity_input: impl Into<String>,
        requested_depth: FiniteTreeDepth,
        work_policy_identity_input: impl Into<String>,
    ) -> Result<Self, TreeExpansionError> {
        let run_identity = run_identity_input.into();
        let work_policy_identity = work_policy_identity_input.into();
        root_identity
            .digest()
            .map_err(|error| replay_error(&error.to_string()))?;
        if root_identity.path != TreePath::root()
            || run_identity.trim().is_empty()
            || work_policy_identity.trim().is_empty()
        {
            return Err(replay_error(
                "invalid root path, run identity, or work policy",
            ));
        }
        Ok(Self {
            root_identity,
            run_identity,
            requested_depth,
            work_policy_identity,
        })
    }

    /// Returns the requested finite depth.
    #[must_use]
    pub const fn requested_depth(&self) -> FiniteTreeDepth {
        self.requested_depth
    }

    pub(crate) const fn root_identity(&self) -> &TreeNodeIdentity {
        &self.root_identity
    }

    pub(crate) fn work_policy_identity(&self) -> &str {
        &self.work_policy_identity
    }

    pub(crate) fn digest(&self) -> Result<[u8; 32], TreeExpansionError> {
        digest_serialized(b"constraint-solver/tree-run/v1", self)
    }
}

/// Complete tree authority plus its only portable projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeterministicTreeRunReport {
    /// Opaque in-process authority reconstructed by checked replay.
    pub authority: TreeExpansionReport,
    /// Timing-free serializable projection.
    pub deterministic: DeterministicTreeExpansionReport,
}

/// Closed work-limited execution outcome.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TreeRunDisposition {
    /// Every required node completed and replay matched.
    Complete(DeterministicTreeRunReport),
    /// Work stopped at an authenticated non-terminal boundary.
    Paused(Box<TreeReplayCheckpoint>),
    /// Execution or replay failed closed.
    Failed(TreeExpansionError),
}
