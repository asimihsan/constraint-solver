// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public typed sidecar mode, evidence, and failure records.

use std::fmt::{Display, Formatter};

use constraint_solver_core::{CanonicalIdentityDigest, FiniteTreeDepth};
use serde::{Deserialize, Serialize};

/// Offline sidecar activation for the diagram proof fixture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagramOracleMode {
    /// Enter the unchanged online path without constructing the sidecar adapter.
    Disabled,
    /// Exhaustively expand every legal action through the requested finite depth.
    Exhaustive {
        /// Arbitrary representable finite tree depth.
        depth: FiniteTreeDepth,
    },
}

/// Deterministic execution path used to prove portable tree-result equivalence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagramOracleTreeExecution {
    /// One in-process exhaustive traversal.
    Monolithic,
    /// Repeated authenticated checkpoint encode/decode and immutable-root replay.
    Resumed {
        /// Positive node-proof work admitted per invocation.
        work_limit: u64,
    },
    /// Canonical prefix shards executed and merged out of order.
    Sharded {
        /// Canonical prefix depth used to derive worker-independent shards.
        prefix_depth: FiniteTreeDepth,
    },
}

/// One incoming node state and sibling-local execution-context observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiagramOracleNodeObservation {
    /// Zero-based fresh domain rebuild ordinal.
    pub rebuild_ordinal: u64,
    /// Root-relative depth derived from the independently cloned lineage.
    pub depth: u32,
    /// Canonical domain-owned state identity.
    pub state_identity: String,
    /// Canonical validated manifest identity for this rebuild.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Applied assignments on this branch only.
    pub lineage: Vec<String>,
    /// Remaining sibling-local deterministic work.
    pub remaining_budget: u64,
    /// Sibling-local deterministic RNG cursor.
    pub rng_cursor: u64,
    /// Sibling-local backend proof-session cursor.
    pub proof_cursor: u64,
    /// Sibling-local controller/history length.
    pub history_len: usize,
    /// Sibling-local complete-state archive length.
    pub archive_len: usize,
    /// Sibling-local report-buffer length.
    pub report_len: usize,
    /// Independent assignment checks completed on this branch.
    pub checker_count: u64,
}

/// Timing-free evidence from one completed exhaustive sidecar run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiagramOracleEvidence {
    /// Requested finite depth.
    pub depth: u32,
    /// Realized node count.
    pub node_count: u64,
    /// Realized edge count.
    pub edge_count: u64,
    /// Non-boundary nodes whose certified action domain was empty.
    pub terminal_node_count: u64,
    /// Number of fresh manifest/problem/domain rebuilds.
    pub domain_rebuilds: u64,
    /// Every sidecar callback, including clone and apply callbacks.
    pub callback_count: u64,
    /// Stable depth-first incoming node observations.
    pub observations: Vec<DiagramOracleNodeObservation>,
}

impl DiagramOracleEvidence {
    /// Serializes the timing-free canonical evidence projection.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, DiagramOracleError> {
        serde_json::to_vec(self)
            .map_err(|error| DiagramOracleError::serialization("sidecar evidence", &error))
    }
}

/// Combined pre-run sidecar evidence and unchanged legacy execution bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiagramOracleRun {
    /// Canonical bytes from the unchanged online CP-backed LNS proof.
    pub legacy_bytes: Vec<u8>,
    /// Whether the pre-run sidecar adapter was constructed.
    pub adapter_constructed: bool,
    /// Total adapter callbacks; zero is authoritative in disabled mode.
    pub sidecar_callbacks: u64,
    /// Exhaustive evidence, absent in disabled mode.
    pub sidecar: Option<DiagramOracleEvidence>,
}

/// Typed front-door failure; no failure is interpreted as a semantic terminal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DiagramOracleError {
    /// Offline adapter construction, generation, proof, clone, apply, or replay failed.
    Sidecar {
        /// Fail-closed diagnostic from the offline authority boundary.
        message: String,
    },
    /// The unchanged online CP-backed LNS path failed.
    Legacy {
        /// Online-path diagnostic.
        message: String,
    },
    /// A canonical evidence projection could not be encoded.
    Serialization {
        /// Projection being encoded.
        stage: &'static str,
        /// Encoding diagnostic.
        message: String,
    },
}

impl DiagramOracleError {
    pub(super) fn sidecar(error: &impl Display) -> Self {
        Self::Sidecar {
            message: error.to_string(),
        }
    }

    pub(super) fn legacy(error: &impl Display) -> Self {
        Self::Legacy {
            message: error.to_string(),
        }
    }

    pub(super) fn serialization(stage: &'static str, error: &impl Display) -> Self {
        Self::Serialization {
            stage,
            message: error.to_string(),
        }
    }
}

impl Display for DiagramOracleError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sidecar { message } => write!(f, "diagram sidecar failed: {message}"),
            Self::Legacy { message } => write!(f, "legacy diagram run failed: {message}"),
            Self::Serialization { stage, message } => {
                write!(f, "failed to serialize {stage}: {message}")
            }
        }
    }
}

impl std::error::Error for DiagramOracleError {}
