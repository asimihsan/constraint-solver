// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Equal-score coverage comparison for the bounded candidate pool.
//!
//! The scratch object is solve-local state. It describes only the offer being
//! considered and is emptied after selection, so it cannot become a second
//! membership or history authority.

use std::{cmp::Ordering, ops::Range};

use super::{AssignmentPoolEntry, PoolProbe, PoolRetentionStats, compare_canonical, compare_probe};

/// Reusable dense work for one equal-score offer.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct CoverageScratch {
    value_keys: Vec<(usize, usize)>,
    value_frequencies: Vec<usize>,
    value_slots: Vec<usize>,
    value_ranges: Vec<Range<usize>>,
    pair_keys: Vec<(usize, usize, usize, usize)>,
    pair_frequencies: Vec<usize>,
    pair_slots: Vec<usize>,
    pair_ranges: Vec<Range<usize>>,
    distances: Vec<usize>,
    canonical_indices: Vec<usize>,
    canonical_candidate: Vec<usize>,
}

impl CoverageScratch {
    pub(super) fn choose<T: AssignmentPoolEntry>(
        &mut self,
        entries: &[T],
        cutoff: i128,
        incoming: &PoolProbe<'_>,
        work: &mut PoolRetentionStats,
    ) -> Option<usize> {
        // A one-entry pool has no pairwise coverage to compare. The caller
        // handles a canonical improvement before reaching this method.
        if entries.len() <= 1 {
            return None;
        }

        self.prepare(entries, incoming, work);
        let mut best: Option<(usize, Coverage, Vec<usize>)> = None;
        for evict in 0..entries.len() {
            if entries[evict].pool_score() != cutoff {
                continue;
            }
            // Preserve every canonical minimum. This includes duplicate
            // minimum keys: each duplicate sees another equal key and stays
            // protected from a diversity-only eviction.
            let is_elite = entries
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != evict)
                .all(|(_, candidate)| compare_canonical(candidate, &entries[evict]).is_ge())
                && compare_probe(incoming, &entries[evict]).is_ge();
            if is_elite {
                continue;
            }
            let coverage = self.coverage(entries, Some(evict));
            self.canonical_order(entries, incoming, Some(evict));
            let better = best.as_ref().is_none_or(|(_, current, order)| {
                coverage > *current
                    || (coverage == *current
                        && canonical_order_cmp(&self.canonical_candidate, order, entries, incoming)
                            .is_lt())
            });
            if better {
                best = Some((evict, coverage, self.canonical_candidate.clone()));
            }
        }

        // Rejection is the current archive, represented through the same
        // dense matrix. Equality rejects, so a tied offer needs a strictly
        // better resulting coverage tuple to enter.
        let reject = self.coverage(entries, None);
        self.canonical_order(entries, incoming, None);
        let selected = best.filter(|(_, candidate, order)| {
            *candidate > reject
                || (*candidate == reject
                    && canonical_order_cmp(order, &self.canonical_candidate, entries, incoming)
                        .is_lt())
        });
        let eviction = selected.map(|(evict, _, _)| evict);
        self.clear();
        eviction
    }

    fn prepare<T: AssignmentPoolEntry>(
        &mut self,
        entries: &[T],
        incoming: &PoolProbe<'_>,
        work: &mut PoolRetentionStats,
    ) {
        self.value_keys.clear();
        self.pair_keys.clear();
        for entry in entries {
            self.value_keys.extend_from_slice(entry.pool_choices());
            append_pair_keys(&mut self.pair_keys, entry.pool_choices());
        }
        self.value_keys.extend_from_slice(incoming.pool_choices());
        append_pair_keys(&mut self.pair_keys, incoming.pool_choices());
        self.value_keys.sort_unstable();
        self.value_keys.dedup();
        self.pair_keys.sort_unstable();
        self.pair_keys.dedup();

        self.value_frequencies.clear();
        self.value_frequencies.resize(self.value_keys.len(), 0);
        self.value_slots.clear();
        self.value_ranges.clear();
        for entry in entries {
            self.push_value_slots(entry.pool_choices(), true);
        }
        self.push_value_slots(incoming.pool_choices(), false);

        self.pair_frequencies.clear();
        self.pair_frequencies.resize(self.pair_keys.len(), 0);
        self.pair_slots.clear();
        self.pair_ranges.clear();
        for entry in entries {
            self.push_pair_slots(entry.pool_choices(), true);
        }
        self.push_pair_slots(incoming.pool_choices(), false);

        // The matrix has one row and column for each retained entry and one for
        // the virtual incoming entry. Hamming work is charged only here;
        // later eviction scans read these cells without recomputing it.
        let size = entries.len() + 1;
        self.canonical_indices.clear();
        self.canonical_indices.extend(0..entries.len());
        self.canonical_indices.sort_by(|left, right| {
            entries[*left]
                .pool_canonical_key()
                .cmp(entries[*right].pool_canonical_key())
                .then_with(|| left.cmp(right))
        });
        self.distances.clear();
        self.distances.resize(size.saturating_mul(size), 0);
        for left in 0..size {
            let left_choices = if left == entries.len() {
                incoming.pool_choices()
            } else {
                entries[left].pool_choices()
            };
            for right in 0..left {
                let right_choices = if right == entries.len() {
                    incoming.pool_choices()
                } else {
                    entries[right].pool_choices()
                };
                let distance = hamming(left_choices, right_choices, work);
                self.distances[left * size + right] = distance;
                self.distances[right * size + left] = distance;
            }
        }
    }

    fn push_value_slots(&mut self, choices: &[(usize, usize)], in_current_pool: bool) {
        let start = self.value_slots.len();
        self.value_slots.extend(choices.iter().map(|choice| {
            let slot = self.value_keys.partition_point(|key| key < choice);
            debug_assert_eq!(
                self.value_keys.get(slot),
                Some(choice),
                "compressed value key must be present"
            );
            slot
        }));
        dedup_tail(&mut self.value_slots, start);
        if in_current_pool {
            for &slot in &self.value_slots[start..] {
                self.value_frequencies[slot] += 1;
            }
        }
        self.value_ranges.push(start..self.value_slots.len());
    }

    fn push_pair_slots(&mut self, choices: &[(usize, usize)], in_current_pool: bool) {
        let start = self.pair_slots.len();
        for (left_index, &(left_item, left_candidate)) in choices.iter().enumerate() {
            for &(right_item, right_candidate) in choices.iter().skip(left_index + 1) {
                if left_item != right_item {
                    let pair = (left_item, left_candidate, right_item, right_candidate);
                    let slot = self.pair_keys.partition_point(|key| key < &pair);
                    debug_assert_eq!(
                        self.pair_keys.get(slot),
                        Some(&pair),
                        "compressed pair key must be present"
                    );
                    self.pair_slots.push(slot);
                }
            }
        }
        dedup_tail(&mut self.pair_slots, start);
        if in_current_pool {
            for &slot in &self.pair_slots[start..] {
                self.pair_frequencies[slot] += 1;
            }
        }
        self.pair_ranges.push(start..self.pair_slots.len());
    }

    fn coverage<T: AssignmentPoolEntry>(&self, entries: &[T], evict: Option<usize>) -> Coverage {
        let values = distinct_after_eviction(
            &self.value_frequencies,
            &self.value_slots,
            &self.value_ranges,
            evict,
        );
        let pairs = distinct_after_eviction(
            &self.pair_frequencies,
            &self.pair_slots,
            &self.pair_ranges,
            evict,
        );
        let size = entries.len() + 1;
        let mut min_hamming = usize::MAX;
        let mut total_hamming = 0_usize;
        let mut pair_count = 0_usize;
        for left in 0..size {
            if evict == Some(left) || (evict.is_none() && left == entries.len()) {
                continue;
            }
            for right in (left + 1)..size {
                if evict == Some(right) || (evict.is_none() && right == entries.len()) {
                    continue;
                }
                let distance = self.distances[left * size + right];
                min_hamming = min_hamming.min(distance);
                total_hamming = total_hamming.saturating_add(distance);
                pair_count += 1;
            }
        }

        Coverage {
            distinct_values: values,
            distinct_pairs: pairs,
            min_hamming: if pair_count == 0 { 0 } else { min_hamming },
            total_hamming,
        }
    }

    fn canonical_order<T: AssignmentPoolEntry>(
        &mut self,
        entries: &[T],
        incoming: &PoolProbe<'_>,
        evict: Option<usize>,
    ) {
        self.canonical_candidate.clear();
        let incoming_index = entries.len();
        let mut inserted = evict.is_none();
        for &index in &self.canonical_indices {
            if evict == Some(index) {
                continue;
            }
            if !inserted && incoming.pool_canonical_key() <= entries[index].pool_canonical_key() {
                self.canonical_candidate.push(incoming_index);
                inserted = true;
            }
            self.canonical_candidate.push(index);
        }
        if !inserted {
            self.canonical_candidate.push(incoming_index);
        }
    }

    fn clear(&mut self) {
        self.value_keys.clear();
        self.value_frequencies.clear();
        self.value_slots.clear();
        self.value_ranges.clear();
        self.pair_keys.clear();
        self.pair_frequencies.clear();
        self.pair_slots.clear();
        self.pair_ranges.clear();
        self.distances.clear();
        self.canonical_indices.clear();
        self.canonical_candidate.clear();
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Coverage {
    distinct_values: usize,
    distinct_pairs: usize,
    min_hamming: usize,
    total_hamming: usize,
}

impl Ord for Coverage {
    fn cmp(&self, other: &Self) -> Ordering {
        self.distinct_values
            .cmp(&other.distinct_values)
            .then_with(|| self.distinct_pairs.cmp(&other.distinct_pairs))
            .then_with(|| self.min_hamming.cmp(&other.min_hamming))
            .then_with(|| self.total_hamming.cmp(&other.total_hamming))
    }
}

impl PartialOrd for Coverage {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn canonical_order_cmp<T: AssignmentPoolEntry>(
    left: &[usize],
    right: &[usize],
    entries: &[T],
    incoming: &PoolProbe<'_>,
) -> Ordering {
    left.iter()
        .zip(right)
        .map(|(left_index, right_index)| {
            let left_key = if *left_index == entries.len() {
                incoming.pool_canonical_key()
            } else {
                entries[*left_index].pool_canonical_key()
            };
            let right_key = if *right_index == entries.len() {
                incoming.pool_canonical_key()
            } else {
                entries[*right_index].pool_canonical_key()
            };
            left_key.cmp(right_key)
        })
        .find(|ordering| *ordering != Ordering::Equal)
        .unwrap_or_else(|| left.len().cmp(&right.len()))
}

fn distinct_after_eviction(
    frequencies: &[usize],
    slots: &[usize],
    ranges: &[Range<usize>],
    evict: Option<usize>,
) -> usize {
    let base = frequencies
        .iter()
        .filter(|frequency| **frequency > 0)
        .count();
    let Some(eviction_index) = evict else {
        return base;
    };
    let evicted = &slots[ranges[eviction_index].clone()];
    let incoming = &slots[ranges[ranges.len() - 1].clone()];
    let removed = evicted
        .iter()
        .filter(|slot| frequencies[**slot] == 1 && incoming.binary_search(slot).is_err())
        .count();
    let added = incoming
        .iter()
        .filter(|slot| frequencies[**slot] == 0 && evicted.binary_search(slot).is_err())
        .count();
    base - removed + added
}

fn dedup_tail<T: Ord>(values: &mut Vec<T>, start: usize) {
    values[start..].sort_unstable();
    let mut write = start;
    for read in (start + 1)..values.len() {
        if values[read] != values[write] {
            write += 1;
            values.swap(write, read);
        }
    }
    values.truncate(if values.is_empty() { 0 } else { write + 1 });
}

fn hamming(
    first: &[(usize, usize)],
    second: &[(usize, usize)],
    work: &mut PoolRetentionStats,
) -> usize {
    work.hamming_evaluations = work.hamming_evaluations.saturating_add(1);
    first
        .iter()
        .zip(second)
        .filter(|(first_choice, second_choice)| {
            work.hamming_coordinates = work.hamming_coordinates.saturating_add(1);
            first_choice != second_choice
        })
        .count()
}

fn append_pair_keys(target: &mut Vec<(usize, usize, usize, usize)>, choices: &[(usize, usize)]) {
    for (left_index, &(left_item, left_candidate)) in choices.iter().enumerate() {
        for &(right_item, right_candidate) in choices.iter().skip(left_index + 1) {
            if left_item != right_item {
                target.push((left_item, left_candidate, right_item, right_candidate));
            }
        }
    }
}
