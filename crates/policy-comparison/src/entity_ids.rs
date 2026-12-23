// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Precomputed `"{prefix}:{index}"` entity identifiers for the comparison harness.
//!
//! Comparison domains address entities by index, but the solver API takes owned
//! [`EntityId`]s, so the harness has to hand one out per entity per iteration.
//! Formatting each ID on demand can allocate as the string grows.
//! Precompute the IDs once so each use only needs an exact-size clone and the
//! benchmark measures less harness work.

#![allow(
    clippy::redundant_pub_crate,
    reason = "This private module's items are crate-internal harness plumbing, not \
              re-exported; `pub(crate)` states that intent and `pub` would instead \
              trip `unreachable_pub`."
)]

use std::sync::Arc;

use constraint_solver_core::EntityId;

/// The canonical entity IDs of one comparison domain, indexed by entity index.
///
/// Cheap to share: [`run_case`](crate::harness) builds one and hands an
/// [`Arc`] to the problem, each destroy selector, and the repair backend.
#[derive(Clone, Debug)]
pub(crate) struct EntityIdCache {
    ids: Vec<EntityId>,
}

impl EntityIdCache {
    /// Precomputes `"{prefix}:{index}"` for every `index` in `0..count`.
    pub(crate) fn new(prefix: &str, count: usize) -> Arc<Self> {
        let ids = (0..count)
            .map(|index| EntityId::from(format!("{prefix}:{index}")))
            .collect();
        Arc::new(Self { ids })
    }

    /// Returns the canonical ID for `index`, or `None` when out of range.
    pub(crate) fn get(&self, index: usize) -> Option<&EntityId> {
        self.ids.get(index)
    }
}

/// Decodes `"{prefix}:{index}"` back to its entity index.
///
/// The inverse of the encoding [`EntityIdCache`] precomputes: the solver hands
/// back owned [`EntityId`]s, and domains address entities by index. Parsing is
/// allocation-free, so it stays a plain function rather than a reverse map.
pub(crate) fn entity_index(prefix: &str, entity: &EntityId) -> Option<usize> {
    entity
        .as_str()
        .strip_prefix(prefix)?
        .strip_prefix(':')?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_ids_match_the_formatted_encoding() {
        let cache = EntityIdCache::new("tsp", 3);
        for index in 0..3 {
            let expected = EntityId::from(format!("tsp:{index}"));
            assert_eq!(cache.get(index), Some(&expected));
        }
        assert_eq!(cache.get(3), None);
    }
}
