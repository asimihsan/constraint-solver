// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You may obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Straightforward coverage chooser retained only for the one-build study.
//!
//! This is the pre-incremental implementation copied into a feature-gated
//! module so the study compares two mechanisms through the same pool
//! admission, materialization, and output authority. It is not a production
//! fallback and cannot be selected by the ordinary constructor.

use std::cmp::Ordering;

use super::{AssignmentPoolEntry, PoolProbe, PoolRetentionStats};

/// Mechanisms available to the feature-gated retention study.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssignmentCoverageStudyMechanism {
    /// Recompute the full retained archive for every candidate eviction.
    OriginalReference,
    /// Build one dense matrix and reuse its cells for the candidate scan.
    Incremental,
}

/// Chooses one tied retained entry using the original complete-archive comparison.
pub(super) fn choose<T: AssignmentPoolEntry>(
    entries: &[T],
    cutoff: i128,
    incoming: &PoolProbe<'_>,
    work: &mut PoolRetentionStats,
) -> Option<usize> {
    let mut best: Option<(usize, Coverage)> = None;
    for index in 0..entries.len() {
        if entries[index].pool_score() != cutoff {
            continue;
        }
        // The canonical elite is never evicted. If the incoming entry is the
        // new elite, the old elite is naturally not the canonical minimum of
        // the resulting set and remains eligible by value.
        let is_elite = entries
            .iter()
            .enumerate()
            .filter(|(candidate_index, _)| *candidate_index != index)
            .all(|(_, candidate)| super::compare_canonical(candidate, &entries[index]).is_ge())
            && super::compare_probe(incoming, &entries[index]).is_ge();
        if is_elite && entries[index].pool_score() == cutoff {
            continue;
        }
        let coverage = after_eviction(entries, index, Some(incoming), work);
        if best.as_ref().is_none_or(|(_, current)| coverage > *current) {
            best = Some((index, coverage));
        }
    }
    // Evaluating rejection as a virtual retained archive keeps its tie policy
    // identical to replacement selection. Equality rejects.
    let reject = after_eviction(entries, entries.len(), None, work);
    if best.as_ref().is_none_or(|(_, current)| reject >= *current) {
        None
    } else {
        best.map(|(index, _)| index)
    }
}

fn after_eviction<T: AssignmentPoolEntry>(
    entries: &[T],
    evict: usize,
    incoming: Option<&PoolProbe<'_>>,
    work: &mut PoolRetentionStats,
) -> Coverage {
    let mut choices = Vec::new();
    let mut pairs = Vec::new();
    let mut min_hamming = usize::MAX;
    let mut total_hamming = 0_usize;
    let mut pair_count = 0_usize;
    let mut retained = entries
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != evict)
        .map(|(_, entry)| PoolView::Entry(entry))
        .collect::<Vec<_>>();
    if evict != entries.len()
        && let Some(candidate) = incoming
    {
        retained.push(PoolView::Probe(candidate));
    }
    for (left_index, left) in retained.iter().enumerate() {
        choices.extend_from_slice(left.choices());
        for (right_index, right) in retained.iter().enumerate() {
            if right_index <= left_index {
                continue;
            }
            let distance = hamming(left.choices(), right.choices(), work);
            min_hamming = min_hamming.min(distance);
            total_hamming = total_hamming.saturating_add(distance);
            pair_count += 1;
        }
        pairs.extend(pairwise_choices(left.choices()));
    }
    let mut canonical = retained.iter().map(PoolView::canonical).collect::<Vec<_>>();
    canonical.sort();
    choices.sort_unstable();
    choices.dedup();
    pairs.sort_unstable();
    pairs.dedup();
    Coverage {
        distinct_values: choices.len(),
        distinct_pairs: pairs.len(),
        min_hamming: if pair_count == 0 { 0 } else { min_hamming },
        total_hamming,
        canonical,
    }
}

enum PoolView<'pool, 'entry, T: AssignmentPoolEntry> {
    Entry(&'pool T),
    Probe(&'pool PoolProbe<'entry>),
}

impl<T: AssignmentPoolEntry> PoolView<'_, '_, T> {
    fn choices(&self) -> &[(usize, usize)] {
        match self {
            Self::Entry(entry) => entry.pool_choices(),
            Self::Probe(probe) => probe.pool_choices(),
        }
    }

    fn canonical(&self) -> Vec<(usize, usize)> {
        match self {
            Self::Entry(entry) => entry.pool_canonical_key().to_vec(),
            Self::Probe(probe) => probe.pool_canonical_key().to_vec(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Coverage {
    distinct_values: usize,
    distinct_pairs: usize,
    min_hamming: usize,
    total_hamming: usize,
    canonical: Vec<Vec<(usize, usize)>>,
}

impl Ord for Coverage {
    fn cmp(&self, other: &Self) -> Ordering {
        self.distinct_values
            .cmp(&other.distinct_values)
            .then_with(|| self.distinct_pairs.cmp(&other.distinct_pairs))
            .then_with(|| self.min_hamming.cmp(&other.min_hamming))
            .then_with(|| self.total_hamming.cmp(&other.total_hamming))
            .then_with(|| other.canonical.cmp(&self.canonical))
    }
}

impl PartialOrd for Coverage {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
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

fn pairwise_choices(choices: &[(usize, usize)]) -> Vec<(usize, usize, usize, usize)> {
    let mut pairs = Vec::new();
    for (left_index, &(left_item, left_candidate)) in choices.iter().enumerate() {
        for &(right_item, right_candidate) in choices.iter().skip(left_index + 1) {
            if left_item != right_item {
                pairs.push((left_item, left_candidate, right_item, right_candidate));
            }
        }
    }
    pairs
}
