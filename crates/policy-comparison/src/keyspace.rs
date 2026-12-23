// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Random-key ordering helpers shared by the key-encoded fixtures.
//!
//! An ordering is realized by sorting entities on ascending `(key, index)`.
//! Insertion between two frozen neighbors assigns the midpoint key, which
//! halves the neighbor gap; [`has_viable_gap`] lets repair skip positions
//! whose gap is exhausted so an inserted key can no longer collide with its
//! predecessor and silently realize a different position than repair chose.

/// Spacing between consecutive initial keys (2^40 leaves 40 midpoint splits
/// per gap before exhaustion; ranks up to ~2^22 stay clear of `i64::MAX`).
pub const KEY_GAP: i64 = 1_i64 << 40;

/// Key of the entity at `position` in the realized ordering.
pub fn key_at(values: &[i64], ordered: &[usize], position: usize) -> Option<i64> {
    ordered
        .get(position)
        .and_then(|entity| values.get(*entity))
        .copied()
}

/// Key that places an inserted entity at `position` within `ordered`.
///
/// Interior insertions take the neighbor midpoint; boundary insertions extend
/// the key range by [`KEY_GAP`]. Callers should prefer positions for which
/// [`has_viable_gap`] holds, so the midpoint is strictly between both
/// neighbors.
pub fn insertion_key(values: &[i64], ordered: &[usize], position: usize) -> i64 {
    let before = position
        .checked_sub(1)
        .and_then(|index| key_at(values, ordered, index));
    let after = key_at(values, ordered, position);
    match (before, after) {
        (Some(lower), Some(upper)) => lower.midpoint(upper),
        (Some(lower), None) => lower.saturating_add(KEY_GAP),
        (None, Some(upper)) => upper.saturating_sub(KEY_GAP),
        (None, None) => 0,
    }
}

/// Whether inserting at `position` yields a key strictly between neighbors.
///
/// Boundary positions are always viable (the key range extends outward);
/// interior positions need a neighbor gap of at least two.
pub fn has_viable_gap(values: &[i64], ordered: &[usize], position: usize) -> bool {
    let before = position
        .checked_sub(1)
        .and_then(|index| key_at(values, ordered, index));
    let after = key_at(values, ordered, position);
    match (before, after) {
        (Some(lower), Some(upper)) => upper.saturating_sub(lower) >= 2,
        _boundary => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interior_midpoints_stay_strictly_between_viable_neighbors() {
        let values = vec![0_i64, 100, 101];
        let ordered = vec![0_usize, 1, 2];
        assert!(has_viable_gap(&values, &ordered, 1));
        let key = insertion_key(&values, &ordered, 1);
        assert!(key > 0 && key < 100);
        assert!(
            !has_viable_gap(&values, &ordered, 2),
            "gap of one is exhausted"
        );
    }

    #[test]
    fn boundary_positions_are_always_viable() {
        let values = vec![5_i64];
        let ordered = vec![0_usize];
        assert!(has_viable_gap(&values, &ordered, 0));
        assert!(has_viable_gap(&values, &ordered, 1));
        assert_eq!(insertion_key(&values, &ordered, 0), 5 - KEY_GAP);
        assert_eq!(insertion_key(&values, &ordered, 1), 5 + KEY_GAP);
    }
}
