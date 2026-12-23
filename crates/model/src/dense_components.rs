// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Checked dense undirected connectivity with canonical CSR partitions.
//!
//! Union by rank and iterative compression follow the classical union-find
//! construction (Schrijvers/Frühwirth, *Optimal Union-Find in Constraint
//! Handling Rules*, section 2). Canonical ordering and checked storage admission
//! are additional API contracts. Allocation remains ordinary Rust allocation:
//! admission rejects invalid layouts, not allocator scarcity or OS overcommit.

use std::alloc::Layout;
use std::mem::size_of;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Caller intent to connect two dense slots; admission belongs to the owner.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct DenseJoin {
    left: u32,
    right: u32,
}

impl DenseJoin {
    /// Names both endpoints without assuming any particular vertex universe.
    #[must_use]
    pub const fn new(left: u32, right: u32) -> Self {
        Self { left, right }
    }
}

/// Concrete storage whose layout is checked before any component allocation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum DenseComponentBuffer {
    /// Mutable union roots.
    Parents,
    /// Union ranks (at most 32 in the full u32 universe).
    Ranks,
    /// Temporary root-to-canonical-component lookup.
    RootComponents,
    /// Canonical component ordinal for every vertex.
    ComponentIndex,
    /// CSR prefix offsets, including the final extent.
    Offsets,
    /// Canonically ordered vertex membership.
    Members,
    /// Temporary per-component cardinalities.
    Counts,
    /// Temporary per-component CSR write positions.
    Cursors,
}

/// Whole portable cause of refused count, storage layout, join or query.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize, Error)]
pub enum DenseComponentError {
    /// Cardinality exceeds the full dense u32 slot universe.
    #[error("dense vertex count {requested_count} exceeds {max_count}")]
    CountOutsideSlotDomain {
        /// Requested cardinality, never narrowed to a slot.
        requested_count: u64,
        /// Maximum cardinality, including slot `u32::MAX`.
        max_count: u64,
    },
    /// An actual buffer cannot be addressed or represented as a Rust array.
    #[error(
        "dense buffer {buffer:?} for {vertex_count} vertices requires {entries} entries of {element_bytes} bytes, addressable limit {addressable_bytes}"
    )]
    UnaddressableBuffer {
        /// Requested vertex cardinality.
        vertex_count: u64,
        /// Exact concrete buffer role.
        buffer: DenseComponentBuffer,
        /// Required buffer entry count (including CSR n+1).
        entries: u64,
        /// Actual element size on this target.
        element_bytes: u64,
        /// Maximum admitted byte extent on this target.
        addressable_bytes: u64,
    },
    /// At least one join endpoint lies outside this owner's universe.
    #[error("dense join {join:?} is outside {vertex_count} vertices")]
    InvalidJoin {
        /// Admitted owner cardinality.
        vertex_count: u64,
        /// Both requested operands, including a valid first endpoint.
        join: DenseJoin,
    },
    /// A partition lookup names a vertex outside its universe.
    #[error("dense vertex {vertex} is outside {vertex_count} vertices")]
    InvalidVertex {
        /// Admitted partition cardinality.
        vertex_count: u64,
        /// Requested slot.
        vertex: u32,
    },
}

/// Admitted mutable dense connectivity; authoritative state cannot be decoded.
#[derive(Clone, Debug)]
pub struct DenseComponents {
    parent: Vec<u32>,
    rank: Vec<u8>,
}

impl DenseComponents {
    /// Creates all isolates after complete count/layout admission.
    ///
    /// Supports cardinalities through 2^32 on addressable targets. All builder,
    /// partition and temporary buffers are preflighted before allocating any.
    /// This Result does not promise recovery from allocator exhaustion.
    pub fn try_new(vertex_count: u64) -> Result<Self, DenseComponentError> {
        let count = preflight(vertex_count, portable_count(isize::MAX.unsigned_abs()))?;
        Ok(Self {
            parent: (0..count).map(slot).collect(),
            rank: vec![0; count],
        })
    }

    /// Joins after checking both endpoints before any compression or mutation.
    /// Self, reversed and repeated joins are idempotent.
    pub fn join(&mut self, join: DenseJoin) -> Result<(), DenseComponentError> {
        let count = portable_count(self.parent.len());
        if u64::from(join.left) >= count || u64::from(join.right) >= count {
            return Err(DenseComponentError::InvalidJoin {
                vertex_count: count,
                join,
            });
        }
        let left = self.compress(index(u64::from(join.left)));
        let right = self.compress(index(u64::from(join.right)));
        if left != right {
            match self.rank[left].cmp(&self.rank[right]) {
                std::cmp::Ordering::Less => self.parent[left] = slot(right),
                std::cmp::Ordering::Greater => self.parent[right] = slot(left),
                std::cmp::Ordering::Equal => {
                    self.parent[right] = slot(left);
                    // Equal-rank union doubles minimum tree size. The admitted
                    // universe therefore bounds rank by log2(2^32) = 32.
                    self.rank[left] += 1;
                }
            }
        }
        Ok(())
    }

    /// Materializes canonical CSR membership without changing the builder.
    /// Includes isolates; components are ordered by minimum member and members
    /// ascend. Incidental union roots and edge order cannot affect output.
    #[must_use]
    pub fn partition(&self) -> DensePartition {
        let count = self.parent.len();
        let mut root_components = vec![None; count];
        let mut component_of = vec![0; count];
        let mut counts = vec![0_u64; count];
        let mut component_count = 0;
        for (vertex, component) in component_of.iter_mut().enumerate() {
            let root = self.root(vertex);
            let ordinal = *root_components[root].get_or_insert_with(|| {
                let ordinal = slot(component_count);
                component_count += 1;
                ordinal
            });
            *component = ordinal;
            counts[index(u64::from(ordinal))] += 1;
        }
        let mut offsets = Vec::with_capacity(component_count + 1);
        offsets.push(0);
        let mut total = 0;
        for size in &counts[..component_count] {
            total += size;
            offsets.push(total);
        }
        let mut cursors = offsets[..component_count].to_vec();
        let mut members = vec![0; count];
        for (vertex, ordinal) in component_of.iter().enumerate() {
            let cursor = &mut cursors[index(u64::from(*ordinal))];
            members[index(*cursor)] = slot(vertex);
            *cursor += 1;
        }
        DensePartition {
            component_of,
            offsets,
            members,
        }
    }

    fn root(&self, mut vertex: usize) -> usize {
        while self.parent[vertex] != slot(vertex) {
            vertex = index(u64::from(self.parent[vertex]));
        }
        vertex
    }

    fn compress(&mut self, mut vertex: usize) -> usize {
        let root = self.root(vertex);
        while self.parent[vertex] != slot(root) {
            let next = index(u64::from(self.parent[vertex]));
            self.parent[vertex] = slot(root);
            vertex = next;
        }
        root
    }
}

/// Immutable canonical CSR facts. Serialized fields use only portable widths;
/// no unchecked deserializer or Default can manufacture authoritative output.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DensePartition {
    component_of: Vec<u32>,
    offsets: Vec<u64>,
    members: Vec<u32>,
}

impl DensePartition {
    /// Returns the full cardinality, which may be 2^32.
    #[must_use]
    pub fn vertex_count(&self) -> u64 {
        portable_count(self.members.len())
    }

    /// Returns the number of components, including isolates.
    #[must_use]
    pub fn component_count(&self) -> u64 {
        portable_count(self.offsets.len() - 1)
    }

    /// Returns a checked canonical component ordinal for a vertex.
    pub fn component_of(&self, vertex: u32) -> Result<u32, DenseComponentError> {
        if u64::from(vertex) >= self.vertex_count() {
            return Err(DenseComponentError::InvalidVertex {
                vertex_count: self.vertex_count(),
                vertex,
            });
        }
        Ok(self.component_of[index(u64::from(vertex))])
    }

    /// Iterates nonempty components by ascending minimum member.
    pub fn components(&self) -> impl ExactSizeIterator<Item = &[u32]> {
        self.offsets
            .iter()
            .zip(self.offsets.iter().skip(1))
            .map(|(&start, &end)| &self.members[index(start)..index(end)])
    }

    /// Iterates portable component cardinalities in canonical component order.
    pub fn component_sizes(&self) -> impl ExactSizeIterator<Item = u64> + '_ {
        self.offsets
            .iter()
            .zip(self.offsets.iter().skip(1))
            .map(|(&start, &end)| end - start)
    }
}

fn preflight(vertex_count: u64, addressable_bytes: u64) -> Result<usize, DenseComponentError> {
    use DenseComponentBuffer as Buffer;

    let max_count = u64::from(u32::MAX) + 1;
    if vertex_count > max_count {
        return Err(DenseComponentError::CountOutsideSlotDomain {
            requested_count: vertex_count,
            max_count,
        });
    }
    check_buffer::<u32>(
        vertex_count,
        Buffer::Parents,
        vertex_count,
        addressable_bytes,
    )?;
    check_buffer::<u8>(vertex_count, Buffer::Ranks, vertex_count, addressable_bytes)?;
    check_buffer::<Option<u32>>(
        vertex_count,
        Buffer::RootComponents,
        vertex_count,
        addressable_bytes,
    )?;
    check_buffer::<u32>(
        vertex_count,
        Buffer::ComponentIndex,
        vertex_count,
        addressable_bytes,
    )?;
    check_buffer::<u64>(
        vertex_count,
        Buffer::Offsets,
        vertex_count + 1,
        addressable_bytes,
    )?;
    check_buffer::<u32>(
        vertex_count,
        Buffer::Members,
        vertex_count,
        addressable_bytes,
    )?;
    check_buffer::<u64>(
        vertex_count,
        Buffer::Counts,
        vertex_count,
        addressable_bytes,
    )?;
    check_buffer::<u64>(
        vertex_count,
        Buffer::Cursors,
        vertex_count,
        addressable_bytes,
    )?;
    Ok(index(vertex_count))
}

fn check_buffer<T>(
    vertex_count: u64,
    buffer: DenseComponentBuffer,
    entries: u64,
    addressable_bytes: u64,
) -> Result<(), DenseComponentError> {
    let element_bytes = portable_count(size_of::<T>());
    let fits = entries
        .checked_mul(element_bytes)
        .is_some_and(|bytes| bytes <= addressable_bytes)
        && usize::try_from(entries).is_ok_and(|count| Layout::array::<T>(count).is_ok());
    if !fits {
        return Err(DenseComponentError::UnaddressableBuffer {
            vertex_count,
            buffer,
            entries,
            element_bytes,
            addressable_bytes,
        });
    }
    Ok(())
}

// These primitive helpers rely on the private owner's admitted buffer/slot
// invariants. The scoped expectations expose that obligation to lint/review;
// they are not a type-level proof for arbitrary primitive helper arguments.
#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "all private callers supply vertex indices/component ordinals below admitted parent count <= 2^32, hence <= u32::MAX"
)]
fn slot(value: usize) -> u32 {
    value as u32
}

#[expect(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    reason = "all private callers supply concrete-buffer preflight-admitted counts/offsets or checked live slots in that buffer"
)]
fn index(value: u64) -> usize {
    value as usize
}

#[expect(
    clippy::as_conversions,
    reason = "actual supported native64/WASM32 usize count is widened, not narrowed, to portable u64"
)]
fn portable_count(value: usize) -> u64 {
    value as u64
}

#[cfg(test)]
mod tests;
