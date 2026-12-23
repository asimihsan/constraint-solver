// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{DagError, DagInsertion, SmallDag};

/// Invalid input or interrupted work in a graph-prefix check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DagPrefixError<E> {
    /// The relation must contain exactly `vertices * vertices` bits.
    Length {
        /// Number of relation entries required.
        expected: usize,
        /// Number supplied.
        actual: usize,
    },
    /// A relation axis must be binary.
    Digit {
        /// Position in the descending-significance input.
        index: usize,
        /// Supplied value.
        value: usize,
    },
    /// The caller's work callback interrupted the check.
    Charge(E),
}

/// Reusable, metered rejection of a binary relation's cyclic prefixes.
///
/// Entry zero is the most significant relation bit. Bit `from * n + to`
/// denotes the directed edge `from -> to`. A rejection at prefix `p` proves
/// every assignment sharing the first `p` bits is cyclic, regardless of its
/// suffix. The helper stores only the current transitive closure.
#[derive(Clone, Debug)]
pub struct DagPrefix {
    graph: SmallDag,
}

impl DagPrefix {
    /// Construct a checker for at most [`SmallDag::MAX_VERTICES`] vertices.
    ///
    /// # Errors
    /// Returns [`DagError::TooManyVertices`] for a larger domain.
    pub fn new(vertices: usize) -> Result<Self, DagError> {
        Ok(Self {
            graph: SmallDag::new(vertices)?,
        })
    }

    /// Check a complete relation assignment in descending bit order.
    ///
    /// Every call clears the preceding graph. Reset rows, validation and bit
    /// inspections, and closure update rows are charged before being executed.
    /// The shortest rejecting prefix includes the edge that first closes a
    /// cycle. An invalid digit in an otherwise uninspected suffix is still an
    /// input error. After interruption, the next call starts from an empty graph.
    ///
    /// # Errors
    /// Returns an invalid length/digit or the caller's charging error.
    #[expect(
        clippy::integer_division,
        clippy::integer_division_remainder_used,
        reason = "Row-major ordinal decoding deliberately uses integer quotient and remainder; nonempty relation bits imply a positive vertex count."
    )]
    pub fn check<E>(
        &mut self,
        bits: &[usize],
        mut charge: impl FnMut() -> Result<(), E>,
    ) -> Result<Option<usize>, DagPrefixError<E>> {
        let count = self.graph.rows.len();
        let expected = count * count;
        if bits.len() != expected {
            return Err(DagPrefixError::Length {
                expected,
                actual: bits.len(),
            });
        }
        for (index, &value) in bits.iter().enumerate() {
            charge().map_err(DagPrefixError::Charge)?;
            if value > 1 {
                return Err(DagPrefixError::Digit { index, value });
            }
        }
        for row in &mut self.graph.rows {
            charge().map_err(DagPrefixError::Charge)?;
            *row = 0;
        }
        for (index, &value) in bits.iter().enumerate() {
            charge().map_err(DagPrefixError::Charge)?;
            if value == 0 {
                continue;
            }
            let bit = expected - 1 - index;
            // All arithmetic is bounded by the constructor's 64-vertex limit.
            let from = bit / count;
            let to = bit % count;
            for _ in 0..count {
                charge().map_err(DagPrefixError::Charge)?;
            }
            if self.graph.try_add_edge(from, to) == Ok(DagInsertion::WouldCycle) {
                return Ok(Some(index + 1));
            }
        }
        Ok(None)
    }
}
