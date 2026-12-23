// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Read-only tree report projection and compositional validation.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    CompletionCertificate, FiniteTreeDepth, TreeExpansionError, TreeExpansionReport,
    TreeNodeCertificate, TreePath, ValidatedCompletionCertificate, required_children,
};

impl TreeExpansionReport {
    /// Returns the number of realized nodes, including the root.
    #[must_use]
    pub const fn node_count(&self) -> u64 {
        self.node_count
    }

    /// Returns the number of non-boundary nodes with no legal action.
    #[must_use]
    pub const fn terminal_node_count(&self) -> u64 {
        self.terminal_node_count
    }

    /// Returns the number of expanded action edges.
    #[must_use]
    pub const fn edge_count(&self) -> u64 {
        self.edge_count
    }

    /// Returns compositional node certificates in stable depth-first order.
    #[must_use]
    pub fn nodes(&self) -> &[TreeNodeCertificate] {
        &self.nodes
    }

    /// Validates root presence, child closure, and depth-boundary certificates.
    pub fn validate(&self, depth: FiniteTreeDepth) -> Result<(), TreeExpansionError> {
        let requested_depth = usize::try_from(depth.get())
            .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?;
        let paths = self
            .nodes
            .iter()
            .map(|node| &node.path)
            .collect::<BTreeSet<_>>();
        if paths.len() != self.nodes.len()
            || self
                .nodes
                .iter()
                .filter(|node| node.path.depth() == 0)
                .count()
                != 1
        {
            return Err(TreeExpansionError::InvalidComposition);
        }
        let mut incoming = BTreeMap::<&TreePath, u64>::new();
        let mut edge_count = 0_u64;
        let mut terminal_count = 0_u64;
        for node in &self.nodes {
            if !matches!(
                node.domain_certificate.evidence(),
                CompletionCertificate::Aggregate(_)
            ) || node.path.depth() > requested_depth
            {
                return Err(TreeExpansionError::InvalidComposition);
            }
            let at_boundary = node.path.depth() == requested_depth;
            let cardinality = node
                .domain_certificate
                .evidence()
                .action_cardinality()
                .ok_or(TreeExpansionError::InvalidComposition)?;
            let expected_children = if at_boundary || cardinality == 0 {
                Vec::new()
            } else {
                required_children(
                    &node.path,
                    usize::try_from(cardinality)
                        .map_err(|_error| TreeExpansionError::ArithmeticOverflow)?,
                    false,
                )?
            };
            if node.depth_boundary != at_boundary
                || node.terminal != (!at_boundary && cardinality == 0)
                || node.required_children != expected_children
            {
                return Err(TreeExpansionError::InvalidComposition);
            }
            if node.terminal {
                terminal_count = terminal_count
                    .checked_add(1)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
            }
            for child in &node.required_children {
                if !paths.contains(&child) {
                    return Err(TreeExpansionError::InvalidComposition);
                }
                let count = incoming.entry(child).or_default();
                *count = count
                    .checked_add(1)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
                edge_count = edge_count
                    .checked_add(1)
                    .ok_or(TreeExpansionError::ArithmeticOverflow)?;
            }
        }
        if self
            .nodes
            .iter()
            .filter(|node| node.path.depth() != 0)
            .any(|node| incoming.get(&node.path).copied() != Some(1))
            || self.node_count != u64::try_from(self.nodes.len()).unwrap_or(u64::MAX)
            || self.edge_count != edge_count
            || self.terminal_node_count != terminal_count
        {
            return Err(TreeExpansionError::InvalidComposition);
        }
        Ok(())
    }
}

impl TreeNodeCertificate {
    /// Returns the canonical root-to-node path.
    #[must_use]
    pub const fn path(&self) -> &TreePath {
        &self.path
    }

    /// Returns the aggregate node-domain certificate.
    #[must_use]
    pub const fn domain_certificate(&self) -> &ValidatedCompletionCertificate {
        &self.domain_certificate
    }

    /// Returns every required child edge in canonical order.
    #[must_use]
    pub fn required_children(&self) -> &[TreePath] {
        &self.required_children
    }

    /// Reports whether this node is at the requested depth boundary.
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
