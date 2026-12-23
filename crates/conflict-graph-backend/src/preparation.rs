// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validation and normalization of an indexed conflict graph.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::map_err_ignore,
    clippy::comparison_chain,
    reason = "prepared graph fields are shared only by backend modules and conversion errors are closed"
)]

use constraint_solver_model::candidate_selection::backend_index::{
    CandidateSelectionIndex, ItemKey,
};
use thiserror::Error;

use crate::{domain_mask::DomainMask, state::DomainState};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NeighborMask {
    pub(crate) item: ItemKey,
    pub(crate) candidates: Vec<u64>,
}

/// One immutable directed candidate-specific conflict arc.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirectedConflictArc {
    /// Source item whose selected candidate activates this arc.
    pub source: ItemKey,
    /// Source candidate ordinal activating this arc.
    pub source_ordinal: usize,
    /// Target item whose domain is filtered.
    pub target: ItemKey,
    /// Candidate values forbidden on the target.
    pub forbidden: Vec<u64>,
}

/// A prepared, normalized conflict graph.
#[derive(Debug)]
pub struct PreparedConflictGraph {
    pub(crate) index: CandidateSelectionIndex,
    pub(crate) item_order: Vec<ItemKey>,
    pub(crate) domains: Vec<DomainState>,
    /// `masks[source][candidate]` contains only actual neighboring items.
    pub(crate) masks: Vec<Vec<Vec<NeighborMask>>>,
    pub(crate) item_neighbors: Vec<Vec<ItemKey>>,
    pub(crate) arcs: Vec<DirectedConflictArc>,
    pub(crate) incoming_arcs: Vec<Vec<usize>>,
}

/// Valid outcomes of preparation.
#[derive(Debug)]
pub enum PrepareOutcome {
    /// Search may begin from this normalized graph.
    Ready(PreparedConflictGraph),
    /// The validated graph has no feasible exact-one assignment.
    Infeasible(PreparedConflictGraph),
}

/// Closed preparation invariant causes.
#[expect(missing_docs, reason = "typed operand fields are serialized evidence")]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum PrepareInvariant {
    /// A dense item key was not present in prepared storage.
    #[error("prepared conflict references a missing item {item}")]
    MissingItem { item: usize },
    /// A candidate ordinal did not fit the local mask.
    #[error("prepared candidate ordinal {ordinal} is outside item {item} local domain")]
    CandidateOrdinal { item: usize, ordinal: usize },
    /// Distinct conflict endpoints resolved to one dense item.
    #[error("distinct conflict endpoints shared dense item key {left}")]
    SharedItemKey { left: usize, right: usize },
    /// A singleton mask had no selected bit.
    #[error("singleton mask for item {item} had no selected ordinal")]
    MissingSingleton { item: usize },
}

/// Typed preparation failure. Raw invalid models are rejected by the index.
#[derive(Debug, Error)]
pub enum PrepareError {
    /// A validated index violated a closed backend invariant.
    #[error("conflict-graph preparation invariant failed: {cause}")]
    InternalInvariant {
        /// The exact owned index involved in the failed preparation.
        index: Box<CandidateSelectionIndex>,
        /// The closed invariant that failed.
        cause: PrepareInvariant,
    },
}

impl PreparedConflictGraph {
    /// Normalizes an owned validated index into dense masks and lifecycle
    /// states. The resulting graph has no borrow into the consumed request.
    pub fn prepare(index: CandidateSelectionIndex) -> Result<PrepareOutcome, PrepareError> {
        let parts = match Self::prepare_parts(&index) {
            Ok(parts) => parts,
            Err(cause) => {
                return Err(PrepareError::InternalInvariant {
                    index: Box::new(index),
                    cause,
                });
            }
        };
        let graph = Self {
            index,
            item_order: parts.item_order,
            domains: parts.domains,
            masks: parts.masks,
            item_neighbors: parts.item_neighbors,
            arcs: parts.arcs,
            incoming_arcs: parts.incoming_arcs,
        };
        if graph.domains.iter().any(DomainState::is_empty) {
            Ok(PrepareOutcome::Infeasible(graph))
        } else {
            Ok(PrepareOutcome::Ready(graph))
        }
    }

    fn prepare_parts(index: &CandidateSelectionIndex) -> Result<PreparedParts, PrepareInvariant> {
        let mut domains = Vec::with_capacity(index.item_count());
        let mut masks = Vec::with_capacity(index.item_count());
        for item in index.item_keys() {
            let width = index.candidate_count_for_item(item);
            let mask = DomainMask::full(width);
            domains.push(
                DomainState::from_mask(mask)
                    .ok_or_else(|| PrepareInvariant::MissingSingleton { item: item.index() })?,
            );
            masks.push(vec![Vec::new(); width]);
        }
        for conflict in index.conflicts() {
            let left = conflict.left();
            let right = conflict.right();
            if left.item() == right.item() {
                if left == right {
                    let ordinal = left.index();
                    let item = left.item().index();
                    let domain = domains
                        .get_mut(item)
                        .ok_or(PrepareInvariant::MissingItem { item })?;
                    let mut current = domain.mask();
                    current.remove(ordinal);
                    *domain = DomainState::from_mask(current)
                        .ok_or(PrepareInvariant::MissingSingleton { item })?;
                }
                continue;
            }
            let li = left.item().index();
            let ri = right.item().index();
            let lo = left.index();
            let ro = right.index();
            if li == ri {
                return Err(PrepareInvariant::SharedItemKey {
                    left: li,
                    right: ri,
                });
            }
            add_neighbor(
                &mut masks,
                li,
                lo,
                right.item(),
                DomainMask::singleton_in_width(ro, index.candidate_count_for_item(right.item()))
                    .words()
                    .to_vec(),
            )?;
            add_neighbor(
                &mut masks,
                ri,
                ro,
                left.item(),
                DomainMask::singleton_in_width(lo, index.candidate_count_for_item(left.item()))
                    .words()
                    .to_vec(),
            )?;
        }
        let item_order: Vec<_> = index.canonical_item_keys().collect();
        let mut canonical_item_rank = vec![0_usize; index.item_count()];
        for (rank, item) in item_order.iter().copied().enumerate() {
            canonical_item_rank[item.index()] = rank;
        }
        fold_neighbor_masks(&mut masks, &canonical_item_rank);
        let (item_neighbors, arcs, incoming_arcs) =
            build_adjacency(index, &masks, &canonical_item_rank)?;
        Ok(PreparedParts {
            item_order,
            domains,
            masks,
            item_neighbors,
            arcs,
            incoming_arcs,
        })
    }

    /// Source index used to map dense keys back to public IDs.
    #[must_use]
    pub const fn index(&self) -> &CandidateSelectionIndex {
        &self.index
    }

    /// Initial lifecycle states, useful for law tests.
    #[must_use]
    pub fn domains(&self) -> &[DomainState] {
        &self.domains
    }

    /// Returns the normalized symmetric neighbor mask for one candidate pair.
    #[must_use]
    pub fn conflict_mask(
        &self,
        source: ItemKey,
        source_ordinal: usize,
        neighbor: ItemKey,
    ) -> Option<Vec<u64>> {
        self.conflict_mask_words(source, source_ordinal, neighbor)
            .map(<[u64]>::to_vec)
    }

    /// Borrows the normalized symmetric neighbor mask for one candidate pair.
    ///
    /// This is the arc's forbidden set, and it is exactly the union of the
    /// source candidate's declared conflict partners on `neighbor`. Conflict
    /// analysis reads it once per no-support premise, so it must not allocate.
    pub(crate) fn conflict_mask_words(
        &self,
        source: ItemKey,
        source_ordinal: usize,
        neighbor: ItemKey,
    ) -> Option<&[u64]> {
        self.masks
            .get(source.index())?
            .get(source_ordinal)?
            .iter()
            .find(|entry| entry.item == neighbor)
            .map(|entry| entry.candidates.as_slice())
    }

    /// Number of normalized directed adjacency entries.
    #[must_use]
    pub fn normalized_neighbor_entry_count(&self) -> usize {
        self.masks.iter().flatten().map(Vec::len).sum()
    }

    /// Returns distinct item-level neighbors in canonical dense order.
    #[must_use]
    pub fn item_neighbors(&self, item: ItemKey) -> &[ItemKey] {
        self.item_neighbors
            .get(item.index())
            .map_or(&[], Vec::as_slice)
    }

    /// Returns all directed candidate arcs in deterministic order.
    #[must_use]
    pub fn arcs(&self) -> &[DirectedConflictArc] {
        &self.arcs
    }

    /// Returns indexes into [`Self::arcs`] entering an item.
    #[must_use]
    pub fn incoming_arcs(&self, item: ItemKey) -> &[usize] {
        self.incoming_arcs
            .get(item.index())
            .map_or(&[], Vec::as_slice)
    }
}

struct PreparedParts {
    item_order: Vec<ItemKey>,
    domains: Vec<DomainState>,
    masks: Vec<Vec<Vec<NeighborMask>>>,
    item_neighbors: Vec<Vec<ItemKey>>,
    arcs: Vec<DirectedConflictArc>,
    incoming_arcs: Vec<Vec<usize>>,
}

type PreparedAdjacency = (Vec<Vec<ItemKey>>, Vec<DirectedConflictArc>, Vec<Vec<usize>>);

fn build_adjacency(
    index: &CandidateSelectionIndex,
    masks: &[Vec<Vec<NeighborMask>>],
    canonical_item_rank: &[usize],
) -> Result<PreparedAdjacency, PrepareInvariant> {
    let mut item_neighbors = vec![Vec::new(); index.item_count()];
    let mut arcs = Vec::new();
    for (source, source_masks) in masks.iter().enumerate() {
        for (source_ordinal, neighbors) in source_masks.iter().enumerate() {
            for neighbor in neighbors {
                item_neighbors[source].push(neighbor.item);
                arcs.push(DirectedConflictArc {
                    source: index
                        .item_key_at(source)
                        .ok_or(PrepareInvariant::MissingItem { item: source })?,
                    source_ordinal,
                    target: neighbor.item,
                    forbidden: neighbor.candidates.clone(),
                });
            }
        }
    }
    for neighbors in &mut item_neighbors {
        neighbors.sort_by_key(|item| canonical_item_rank[item.index()]);
        neighbors.dedup();
    }
    arcs.sort_by(|left, right| {
        canonical_item_rank[left.source.index()]
            .cmp(&canonical_item_rank[right.source.index()])
            .then_with(|| {
                let left_id = index
                    .candidate_keys_for_item(left.source)
                    .get(left.source_ordinal)
                    .map(|candidate| index.candidate_id(*candidate));
                let right_id = index
                    .candidate_keys_for_item(right.source)
                    .get(right.source_ordinal)
                    .map(|candidate| index.candidate_id(*candidate));
                left_id.cmp(&right_id)
            })
            .then_with(|| {
                canonical_item_rank[left.target.index()]
                    .cmp(&canonical_item_rank[right.target.index()])
            })
            .then_with(|| left.source_ordinal.cmp(&right.source_ordinal))
    });
    let mut incoming_arcs = vec![Vec::new(); index.item_count()];
    for (arc_index, arc) in arcs.iter().enumerate() {
        incoming_arcs[arc.target.index()].push(arc_index);
    }
    Ok((item_neighbors, arcs, incoming_arcs))
}

fn fold_neighbor_masks(masks: &mut [Vec<Vec<NeighborMask>>], item_rank: &[usize]) {
    for candidates in masks {
        for neighbors in candidates {
            neighbors.sort_by_key(|entry| item_rank[entry.item.index()]);
            let mut folded: Vec<NeighborMask> = Vec::with_capacity(neighbors.len());
            for entry in neighbors.drain(..) {
                let Some(previous) = folded.last_mut() else {
                    folded.push(entry);
                    continue;
                };
                if previous.item != entry.item {
                    folded.push(entry);
                    continue;
                }
                debug_assert_eq!(
                    previous.candidates.len(),
                    entry.candidates.len(),
                    "neighbor masks retain the target domain width"
                );
                if previous.candidates.len() < entry.candidates.len() {
                    previous.candidates.resize(entry.candidates.len(), 0);
                }
                for (previous_word, entry_word) in
                    previous.candidates.iter_mut().zip(entry.candidates)
                {
                    *previous_word |= entry_word;
                }
            }
            *neighbors = folded;
        }
    }
}

fn add_neighbor(
    masks: &mut [Vec<Vec<NeighborMask>>],
    source: usize,
    ordinal: usize,
    item: ItemKey,
    candidates: Vec<u64>,
) -> Result<(), PrepareInvariant> {
    let Some(items) = masks.get_mut(source) else {
        return Err(PrepareInvariant::MissingItem { item: source });
    };
    let Some(entries) = items.get_mut(ordinal) else {
        return Err(PrepareInvariant::CandidateOrdinal {
            item: source,
            ordinal,
        });
    };
    entries.push(NeighborMask { item, candidates });
    Ok(())
}

#[cfg(test)]
#[path = "preparation_tests.rs"]
mod tests;
