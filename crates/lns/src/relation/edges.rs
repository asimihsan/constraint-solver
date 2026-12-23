// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::{error::Error, fmt};

use super::OrderedValues;

/// One exact endpoint pair in a relation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationEdge<L, R> {
    left: L,
    right: R,
}

impl<L, R> RelationEdge<L, R> {
    /// Creates one edge from the exact endpoint values.
    ///
    /// This constructor intentionally accepts domain values directly rather
    /// than a position or surrogate. [`RelationEdges::try_new`] performs the
    /// membership validation against the authoritative ordered domains.
    pub fn new(left: L, right: R) -> Self {
        Self { left, right }
    }

    /// Borrows the left endpoint.
    pub fn left(&self) -> &L {
        &self.left
    }

    /// Borrows the right endpoint.
    pub fn right(&self) -> &R {
        &self.right
    }

    /// Consumes the edge into its two endpoints.
    pub fn into_parts(self) -> (L, R) {
        (self.left, self.right)
    }
}

/// An ordered set of exact relation edges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationEdges<L, R> {
    edges: Vec<RelationEdge<L, R>>,
}

impl<L: Eq + Clone, R: Eq + Clone> RelationEdges<L, R> {
    /// Retains edges in caller order after validating uniqueness and exact
    /// membership in both supplied domains. The retained caller order is the
    /// semantic edge order; endpoint positions are never used as identity.
    pub fn try_new(
        edges: Vec<RelationEdge<L, R>>,
        left_domain: &OrderedValues<L>,
        right_domain: &OrderedValues<R>,
    ) -> Result<Self, RelationEdgesError<L, R>> {
        Self::validate_slice(&edges, left_domain, right_domain)?;
        Ok(Self { edges })
    }

    pub(super) fn validate_against(
        &self,
        left_domain: &OrderedValues<L>,
        right_domain: &OrderedValues<R>,
    ) -> Result<(), RelationEdgesError<L, R>> {
        Self::validate_slice(&self.edges, left_domain, right_domain)
    }

    fn validate_slice(
        edges: &[RelationEdge<L, R>],
        left_domain: &OrderedValues<L>,
        right_domain: &OrderedValues<R>,
    ) -> Result<(), RelationEdgesError<L, R>> {
        for (edge_position, edge) in edges.iter().enumerate() {
            if !left_domain.as_slice().contains(&edge.left) {
                return Err(RelationEdgesError::LeftOutsideDomain {
                    edge_position,
                    endpoint: edge.left.clone(),
                });
            }
            if !right_domain.as_slice().contains(&edge.right) {
                return Err(RelationEdgesError::RightOutsideDomain {
                    edge_position,
                    endpoint: edge.right.clone(),
                });
            }
            if let Some(first_position) = edges[..edge_position]
                .iter()
                .position(|previous| previous.left == edge.left && previous.right == edge.right)
            {
                return Err(RelationEdgesError::Duplicate {
                    left: edge.left.clone(),
                    right: edge.right.clone(),
                    first_position,
                    duplicate_position: edge_position,
                });
            }
        }
        Ok(())
    }

    /// Borrows edges in their semantic order.
    pub fn as_slice(&self) -> &[RelationEdge<L, R>] {
        &self.edges
    }

    /// Returns the number of retained edges.
    pub fn len(&self) -> usize {
        self.edges.len()
    }

    /// Returns whether no edges were retained.
    pub fn is_empty(&self) -> bool {
        self.edges.is_empty()
    }

    /// Iterates over edges in semantic order.
    pub fn iter(&self) -> std::slice::Iter<'_, RelationEdge<L, R>> {
        self.edges.iter()
    }
}

impl<'edges, L, R> IntoIterator for &'edges RelationEdges<L, R> {
    type Item = &'edges RelationEdge<L, R>;
    type IntoIter = std::slice::Iter<'edges, RelationEdge<L, R>>;

    fn into_iter(self) -> Self::IntoIter {
        self.edges.iter()
    }
}

/// A malformed relation endpoint or duplicate exact edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelationEdgesError<L, R> {
    /// The left endpoint is absent from the supplied left domain.
    LeftOutsideDomain {
        /// The position of the malformed edge in the submitted edge order.
        edge_position: usize,
        /// The exact left endpoint absent from the left domain.
        endpoint: L,
    },
    /// The right endpoint is absent from the supplied right domain.
    RightOutsideDomain {
        /// The position of the malformed edge in the submitted edge order.
        edge_position: usize,
        /// The exact right endpoint absent from the right domain.
        endpoint: R,
    },
    /// The exact edge was already retained at the first position.
    Duplicate {
        /// The exact left endpoint of the repeated edge.
        left: L,
        /// The exact right endpoint of the repeated edge.
        right: R,
        /// The position of the first equal edge.
        first_position: usize,
        /// The later position that repeated the edge.
        duplicate_position: usize,
    },
}

#[expect(
    clippy::use_debug,
    reason = "generic relation operands may not implement Display"
)]
impl<L: fmt::Debug, R: fmt::Debug> fmt::Display for RelationEdgesError<L, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LeftOutsideDomain {
                edge_position,
                endpoint,
            } => write!(
                f,
                "relation edge {edge_position} has outside left endpoint {endpoint:?}"
            ),
            Self::RightOutsideDomain {
                edge_position,
                endpoint,
            } => write!(
                f,
                "relation edge {edge_position} has outside right endpoint {endpoint:?}"
            ),
            Self::Duplicate {
                left,
                right,
                first_position,
                duplicate_position,
            } => write!(
                f,
                "relation edge ({left:?}, {right:?}) repeats at positions {first_position} and {duplicate_position}"
            ),
        }
    }
}

impl<L: fmt::Debug, R: fmt::Debug> Error for RelationEdgesError<L, R> {}
