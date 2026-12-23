// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Timing-free portable projections of checked tree authority.

use std::collections::{BTreeMap, BTreeSet};

use blake3::Hasher;
use serde::{Deserialize, Serialize};

use super::{
    CompletionCertificate, FiniteTreeDepth, TreeExpansionError, TreeExpansionReport,
    TreeNodeCertificate, TreePath, required_children,
};
use crate::domain_enumeration::CertificateDigest;

/// Portable non-authoritative projection of one checked tree node.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DeterministicTreeNodeProjection {
    path: TreePath,
    domain_evidence: CompletionCertificate,
    required_children: Vec<TreePath>,
    depth_boundary: bool,
    terminal: bool,
}

impl DeterministicTreeNodeProjection {
    pub(super) fn from_certificate(node: &TreeNodeCertificate) -> Self {
        Self {
            path: node.path.clone(),
            domain_evidence: node.domain_certificate.evidence().clone(),
            required_children: node.required_children.clone(),
            depth_boundary: node.depth_boundary,
            terminal: node.terminal,
        }
    }

    pub(super) fn checked(
        path: TreePath,
        domain_evidence: CompletionCertificate,
        requested_depth: FiniteTreeDepth,
    ) -> Result<Self, TreeExpansionError> {
        let depth = usize::try_from(requested_depth.get())
            .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
        let cardinality = domain_evidence
            .action_cardinality()
            .ok_or(TreeExpansionError::InvalidComposition)?;
        let at_boundary = path.depth() == depth;
        let terminal = !at_boundary && cardinality == 0;
        let required_children = required_children(
            &path,
            usize::try_from(cardinality)
                .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?,
            at_boundary,
        )?;
        Ok(Self {
            path,
            domain_evidence,
            required_children,
            depth_boundary: at_boundary,
            terminal,
        })
    }

    /// Returns the canonical root-to-node path.
    #[must_use]
    pub const fn path(&self) -> &TreePath {
        &self.path
    }

    /// Returns checked domain evidence as a non-authoritative projection.
    #[must_use]
    pub const fn domain_evidence(&self) -> &CompletionCertificate {
        &self.domain_evidence
    }

    /// Returns canonical required child paths.
    #[must_use]
    pub fn required_children(&self) -> &[TreePath] {
        &self.required_children
    }

    /// Reports whether this node is the requested depth boundary.
    #[must_use]
    pub const fn is_depth_boundary(&self) -> bool {
        self.depth_boundary
    }

    /// Reports whether this non-boundary node has no legal action.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        self.terminal
    }
}

/// Serializable deterministic evidence projection; never proof authority.
///
/// The type intentionally does not implement `Deserialize`. Portable bytes
/// must be replayed and rechecked before opaque authority is reconstructed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DeterministicTreeExpansionReport {
    requested_depth: FiniteTreeDepth,
    node_count: u64,
    terminal_node_count: u64,
    edge_count: u64,
    nodes: Vec<DeterministicTreeNodeProjection>,
}

impl DeterministicTreeExpansionReport {
    /// Projects an already validated opaque report.
    pub fn from_authority(
        report: &TreeExpansionReport,
        depth: FiniteTreeDepth,
    ) -> Result<Self, TreeExpansionError> {
        report.validate(depth)?;
        Self::checked(
            depth,
            report
                .nodes
                .iter()
                .map(DeterministicTreeNodeProjection::from_certificate)
                .collect(),
        )
    }

    pub(super) fn checked(
        depth: FiniteTreeDepth,
        nodes: Vec<DeterministicTreeNodeProjection>,
    ) -> Result<Self, TreeExpansionError> {
        let mut report = Self {
            requested_depth: depth,
            node_count: u64::try_from(nodes.len())
                .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?,
            terminal_node_count: 0,
            edge_count: 0,
            nodes,
        };
        report.recompute_counts()?;
        report.validate()?;
        Ok(report)
    }

    /// Returns canonical JSON bytes with no timing or worker metadata.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, TreeExpansionError> {
        serde_json::to_vec(self).map_err(|error| TreeExpansionError::ReplayEvidence {
            message: error.to_string(),
        })
    }

    /// Returns a stable digest of the canonical portable projection.
    pub fn digest(&self) -> Result<CertificateDigest, TreeExpansionError> {
        let mut hasher = Hasher::new();
        hasher.update(b"constraint-solver/deterministic-tree-report/v1");
        hasher.update(&self.canonical_bytes()?);
        Ok(CertificateDigest::new(*hasher.finalize().as_bytes()))
    }

    /// Returns the requested finite depth.
    #[must_use]
    pub const fn requested_depth(&self) -> FiniteTreeDepth {
        self.requested_depth
    }

    /// Returns deterministic node projections in canonical DFS order.
    #[must_use]
    pub fn nodes(&self) -> &[DeterministicTreeNodeProjection] {
        &self.nodes
    }

    /// Returns the node count.
    #[must_use]
    pub const fn node_count(&self) -> u64 {
        self.node_count
    }

    /// Returns the terminal node count.
    #[must_use]
    pub const fn terminal_node_count(&self) -> u64 {
        self.terminal_node_count
    }

    /// Returns the edge count.
    #[must_use]
    pub const fn edge_count(&self) -> u64 {
        self.edge_count
    }

    fn recompute_counts(&mut self) -> Result<(), TreeExpansionError> {
        self.terminal_node_count =
            u64::try_from(self.nodes.iter().filter(|node| node.terminal).count())
                .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
        self.edge_count = self.nodes.iter().try_fold(0_u64, |count, node| {
            count
                .checked_add(
                    u64::try_from(node.required_children.len())
                        .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?,
                )
                .ok_or(TreeExpansionError::ArithmeticOverflow)
        })?;
        Ok(())
    }

    fn validate(&self) -> Result<(), TreeExpansionError> {
        let paths = self
            .nodes
            .iter()
            .map(|node| &node.path)
            .collect::<BTreeSet<_>>();
        if paths.len() != self.nodes.len()
            || self.nodes.first().map(|node| &node.path) != Some(&TreePath::root())
        {
            return Err(TreeExpansionError::InvalidComposition);
        }
        let mut incoming = BTreeMap::<&TreePath, u64>::new();
        for node in &self.nodes {
            let checked = DeterministicTreeNodeProjection::checked(
                node.path.clone(),
                node.domain_evidence.clone(),
                self.requested_depth,
            )?;
            if checked != *node {
                return Err(TreeExpansionError::InvalidComposition);
            }
            for child in &node.required_children {
                if !paths.contains(child) {
                    return Err(TreeExpansionError::InvalidComposition);
                }
                *incoming.entry(child).or_default() += 1;
            }
        }
        if self
            .nodes
            .iter()
            .skip(1)
            .any(|node| incoming.get(&node.path).copied() != Some(1))
            || self.node_count != u64::try_from(self.nodes.len()).unwrap_or(u64::MAX)
        {
            return Err(TreeExpansionError::InvalidComposition);
        }
        Ok(())
    }
}
