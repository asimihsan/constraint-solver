// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Incremental reachability for a small directed acyclic graph.

mod operations;
mod prefix;
pub use prefix::{DagPrefix, DagPrefixError};

/// A bound violated when constructing or addressing a small DAG.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DagError {
    /// The requested vertex domain exceeds the bitset width.
    TooManyVertices {
        /// Requested number of vertices.
        count: usize,
    },
    /// The vertex is outside this graph's domain.
    VertexOutOfBounds {
        /// Requested vertex index.
        vertex: usize,
        /// Number of vertices in the graph.
        count: usize,
    },
}

/// Whether the new edge was admitted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DagInsertion {
    /// The edge belongs to an acyclic graph after the insertion.
    Accepted,
    /// The edge was rejected and the graph is unchanged.
    WouldCycle,
}

/// Positive-length reachability on up to 64 ordinal vertices.
///
/// Stores the transitive closure, which suffices for cycle checks and
/// reachability queries. Repeated or already implied edges are idempotent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SmallDag {
    rows: Vec<u64>,
}

impl SmallDag {
    /// Maximum number of vertices representable by one reachability row.
    pub const MAX_VERTICES: usize = 64;

    /// Create a graph with the given vertex count and no edges.
    ///
    /// # Errors
    ///
    /// Returns `TooManyVertices` if the count exceeds `MAX_VERTICES`.
    pub fn new(count: usize) -> Result<Self, DagError> {
        if count > Self::MAX_VERTICES {
            return Err(DagError::TooManyVertices { count });
        }
        Ok(Self {
            rows: vec![0; count],
        })
    }

    /// Clear all edges while retaining the vertex domain.
    pub fn clear(&mut self) {
        self.rows.fill(0);
    }

    /// Test for a positive-length path between two vertices.
    ///
    /// # Errors
    ///
    /// Returns `VertexOutOfBounds` for either endpoint outside the domain.
    pub fn reaches(&self, from: usize, to: usize) -> Result<bool, DagError> {
        self.check_vertex(from)?;
        self.check_vertex(to)?;
        Ok(self.rows[from] & vertex_mask(to) != 0)
    }

    /// Admit an edge or leave the graph intact if the edge closes a cycle.
    ///
    /// # Errors
    ///
    /// Returns `VertexOutOfBounds` for either endpoint outside the domain.
    pub fn try_add_edge(&mut self, from: usize, to: usize) -> Result<DagInsertion, DagError> {
        self.check_vertex(from)?;
        self.check_vertex(to)?;
        let predecessor = vertex_mask(from);
        let target = vertex_mask(to);
        if from == to || self.rows[to] & predecessor != 0 {
            return Ok(DagInsertion::WouldCycle);
        }
        let successors = self.rows[to] | target;
        // Every new path uses this edge once. Its source is the edge source
        // or a previous predecessor, and its destination follows the target.
        for (vertex, row) in self.rows.iter_mut().enumerate() {
            let previous = *row;
            *row = operations::update_row!(
                rust_expression,
                vertex,
                from,
                previous,
                predecessor,
                successors
            );
        }
        Ok(DagInsertion::Accepted)
    }

    fn check_vertex(&self, vertex: usize) -> Result<(), DagError> {
        if vertex < self.rows.len() {
            Ok(())
        } else {
            Err(DagError::VertexOutOfBounds {
                vertex,
                count: self.rows.len(),
            })
        }
    }
}

macro_rules! rust_expression {
    ($expression:expr) => {
        $expression
    };
}
use rust_expression;

fn vertex_mask(vertex: usize) -> u64 {
    operations::vertex_mask!(rust_expression, vertex)
}
