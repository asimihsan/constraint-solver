// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent laws for the equal-score assignment-coverage retainer.

use std::collections::BTreeSet;

use proptest::prelude::*;

use super::{AssignmentPoolEntry, BoundedCandidatePool, CandidateSelectionPoolPolicy};

#[derive(Clone, Debug, Eq, PartialEq)]
struct Entry {
    score: i128,
    key: Vec<(usize, usize)>,
}

impl Entry {
    fn new(score: i128, choices: &[usize]) -> Self {
        let key = choices
            .iter()
            .enumerate()
            .map(|(item, candidate)| (item, *candidate))
            .collect();
        Self { score, key }
    }
}

impl AssignmentPoolEntry for Entry {
    fn pool_score(&self) -> i128 {
        self.score
    }

    fn pool_canonical_key(&self) -> &[(usize, usize)] {
        &self.key
    }

    fn pool_choices(&self) -> &[(usize, usize)] {
        &self.key
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Coverage {
    distinct_values: usize,
    distinct_pairs: usize,
    min_hamming: usize,
    total_hamming: usize,
}

fn coverage(entries: &[Entry]) -> Coverage {
    let mut values = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    for entry in entries {
        values.extend(entry.key.iter().copied());
        for (index, left) in entry.key.iter().enumerate() {
            for right in entry.key.iter().skip(index + 1) {
                pairs.insert((*left, *right));
            }
        }
    }
    let distances = entries
        .iter()
        .enumerate()
        .flat_map(|(index, first)| {
            entries.iter().skip(index + 1).map(move |second| {
                first
                    .key
                    .iter()
                    .zip(&second.key)
                    .filter(|(first_choice, second_choice)| first_choice != second_choice)
                    .count()
            })
        })
        .collect::<Vec<_>>();
    Coverage {
        distinct_values: values.len(),
        distinct_pairs: pairs.len(),
        min_hamming: distances.iter().copied().min().unwrap_or(0),
        total_hamming: distances.iter().sum(),
    }
}

fn sorted_keys(pool: &BoundedCandidatePool<Entry>) -> Vec<Vec<(usize, usize)>> {
    pool.clone()
        .into_sorted()
        .0
        .into_iter()
        .map(|entry| entry.key)
        .collect()
}

/// **The law: an admissible equal-score non-elite replacement improves the
/// measured coverage tuple.**
///
/// The condition is intentional. A newly better canonical elite is allowed to
/// reduce coverage because score remains primary; this law only speaks about
/// the tie region where coverage is the policy's governing choice.
#[test]
fn equal_score_non_elite_replacements_are_coverage_monotonic() {
    let mut pool = BoundedCandidatePool::new(
        std::num::NonZeroUsize::new(3).expect("three"),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    let entries = [
        Entry::new(0, &[0, 0, 0, 0, 0]),
        Entry::new(0, &[0, 0, 0, 0, 1]),
        Entry::new(0, &[0, 0, 0, 1, 0]),
        Entry::new(0, &[0, 0, 1, 0, 0]),
        Entry::new(0, &[0, 1, 0, 0, 0]),
        Entry::new(0, &[1, 0, 0, 0, 0]),
        Entry::new(0, &[1, 1, 1, 1, 1]),
    ];
    let mut admitted_replacements = 0_usize;
    for entry in entries {
        let before = pool.clone().into_sorted().0;
        let before_coverage = coverage(&before);
        let before_keys = sorted_keys(&pool);
        pool.offer(entry);
        let after = pool.clone().into_sorted().0;
        let after_keys = sorted_keys(&pool);
        if before.len() == 3 && before_keys != after_keys {
            // The increasing keys and equal scores make the incoming offer a
            // tied non-elite; a changed archive is an actual admission.
            assert!(
                coverage(&after) > before_coverage,
                "admitted tied offer must improve coverage: before={before_coverage:?}, after={:?}",
                coverage(&after)
            );
            admitted_replacements += 1;
        }
    }
    assert!(
        admitted_replacements > 0,
        "fixture must admit a tied replacement"
    );
}

// **The generated law: admissible equal-score non-elite replacement improves
// independently measured coverage.**
//
// The generated suffix is ordered after a fixed admissible prefix, so every
// changed archive is in the equal-score/non-elite tie region. A newly better
// canonical elite is intentionally outside this law's claim.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn generated_equal_score_non_elite_replacements_are_coverage_monotonic(
        suffix in prop::collection::vec(0_u8..=31, 1..=24)
    ) {
        check_non_elite_replacements(&suffix)?;
    }
}

#[test]
fn non_improving_suffixes_still_exercise_a_guaranteed_admission() {
    for suffix in [vec![0], vec![1]] {
        check_non_elite_replacements(&suffix).expect("fixed witness must improve coverage");
    }
}

fn check_non_elite_replacements(suffix: &[u8]) -> Result<(), TestCaseError> {
    let mut generated = vec![
        Entry::new(0, &[0, 0, 0, 0, 0]),
        Entry::new(0, &[0, 0, 0, 0, 1]),
        Entry::new(0, &[0, 0, 0, 1, 0]),
        Entry::new(0, &[0, 0, 1, 0, 0]),
        // Adds a third varying coordinate: value coverage rises from seven
        // to eight before any generated suffix, even if that suffix ties.
        Entry::new(0, &[0, 0, 1, 1, 1]),
    ];
    let mut suffix_entries = Vec::new();
    for value in suffix {
        let choices = [
            1,
            usize::from((value >> 1_u8) & 1_u8),
            usize::from((value >> 2_u8) & 1_u8),
            usize::from((value >> 3_u8) & 1_u8),
            usize::from((value >> 4_u8) & 1_u8),
        ];
        suffix_entries.push(Entry::new(0, &choices));
    }
    suffix_entries.sort_by(|left, right| left.key.cmp(&right.key));
    suffix_entries.dedup_by(|left, right| left.key == right.key);
    generated.extend(suffix_entries);

    let mut pool = BoundedCandidatePool::new(
        std::num::NonZeroUsize::new(3).expect("three"),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    let mut admissions = 0_usize;
    for entry in generated {
        let before = pool.clone().into_sorted().0;
        let before_keys = sorted_keys(&pool);
        let before_coverage = coverage(&before);
        let before_elite = before.first().map(|candidate| candidate.key.clone());
        pool.offer(entry);
        let after = pool.clone().into_sorted().0;
        if before.len() == 3 && before_keys != sorted_keys(&pool) {
            prop_assert!(coverage(&after) > before_coverage);
            prop_assert_eq!(
                after.first().map(|candidate| candidate.key.clone()),
                before_elite,
                "conditioned law must leave the canonical elite unchanged"
            );
            admissions += 1;
        }
    }
    prop_assert!(admissions > 0);
    Ok(())
}

/// **The law: minimum Hamming breaks a tie after values and pairs.**
///
/// These two retained archives have equal independent value/pair coverage;
/// the larger minimum distance wins before total distance is considered.
#[test]
fn minimum_hamming_breaks_value_and_pair_tie() {
    let higher_minimum = [
        Entry::new(0, &[2, 1, 2, 1, 2, 3]),
        Entry::new(1, &[1, 3, 2, 1, 2, 3]),
        Entry::new(1, &[2, 1, 0, 3, 2, 1]),
    ];
    let incoming = Entry::new(1, &[1, 1, 0, 0, 0, 1]);
    let high = coverage(&[
        higher_minimum[0].clone(),
        higher_minimum[2].clone(),
        incoming.clone(),
    ]);
    let low = coverage(&[
        higher_minimum[0].clone(),
        higher_minimum[1].clone(),
        incoming.clone(),
    ]);
    assert_eq!((high.distinct_values, high.distinct_pairs), (12, 39));
    assert_eq!((low.distinct_values, low.distinct_pairs), (12, 39));
    assert_eq!((high.min_hamming, high.total_hamming), (3, 11));
    assert_eq!((low.min_hamming, low.total_hamming), (2, 12));
    let mut pool = BoundedCandidatePool::new(
        std::num::NonZeroUsize::new(3).expect("three"),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    for entry in higher_minimum {
        pool.offer(entry);
    }
    pool.offer(incoming);
    let retained = sorted_keys(&pool);
    assert!(retained.contains(&vec![(0, 1), (1, 1), (2, 0), (3, 0), (4, 0), (5, 1),]));
    assert!(!retained.contains(&vec![(0, 1), (1, 3), (2, 2), (3, 1), (4, 2), (5, 3),]));
}

/// **The law: total Hamming breaks a tie after values, pairs, and minimum
/// distance.**
#[test]
fn total_hamming_breaks_value_pair_and_minimum_tie() {
    let initial = [
        Entry::new(0, &[0, 1, 1]),
        Entry::new(1, &[1, 0, 1]),
        Entry::new(1, &[1, 0, 0]),
        Entry::new(1, &[0, 0, 0]),
    ];
    let incoming = Entry::new(1, &[1, 1, 1]);
    let high = coverage(&[
        initial[0].clone(),
        initial[2].clone(),
        initial[3].clone(),
        incoming.clone(),
    ]);
    let low = coverage(&[
        initial[0].clone(),
        initial[1].clone(),
        initial[3].clone(),
        incoming.clone(),
    ]);
    assert_eq!((high.distinct_values, high.distinct_pairs), (6, 10));
    assert_eq!((low.distinct_values, low.distinct_pairs), (6, 10));
    assert_eq!(high.min_hamming, low.min_hamming);
    assert_eq!((high.min_hamming, high.total_hamming), (1, 12));
    assert_eq!((low.min_hamming, low.total_hamming), (1, 11));
    let mut pool = BoundedCandidatePool::new(
        std::num::NonZeroUsize::new(4).expect("four"),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    for entry in initial {
        pool.offer(entry);
    }
    pool.offer(incoming);
    let retained = sorted_keys(&pool);
    assert!(retained.contains(&vec![(0, 0), (1, 0), (2, 0)]));
    assert!(!retained.contains(&vec![(0, 1), (1, 0), (2, 1)]));
}

/// **The law: pairwise choice coverage is a real tie-breaker.**
///
/// This four-entry sequence has equal distinct-value and Hamming coordinates
/// for the competing evictions; only pair coverage selects the expected
/// archive. It is deliberately independent of a backend traversal.
#[test]
fn pairwise_coverage_breaks_a_value_and_distance_tie() {
    let mut pool = BoundedCandidatePool::new(
        std::num::NonZeroUsize::new(3).expect("three"),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    for choices in [[0, 0, 2, 2, 1], [0, 2, 0, 2, 2], [0, 2, 1, 1, 2]] {
        pool.offer(Entry::new(0, &choices));
    }
    pool.offer(Entry::new(0, &[1, 0, 2, 1, 0]));
    let retained = sorted_keys(&pool);
    assert_eq!(
        retained,
        vec![
            vec![(0, 0), (1, 0), (2, 2), (3, 2), (4, 1)],
            vec![(0, 0), (1, 2), (2, 1), (3, 1), (4, 2)],
            vec![(0, 1), (1, 0), (2, 2), (3, 1), (4, 0)],
        ]
    );
    assert_eq!(coverage(&pool.clone().into_sorted().0).distinct_pairs, 29);
}

/// **The law: a canonical elite cannot be evicted by a tied assignment.**
#[test]
fn coverage_ties_never_evict_the_canonical_elite() {
    let mut pool = BoundedCandidatePool::new(
        std::num::NonZeroUsize::new(2).expect("two"),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    let elite = Entry::new(0, &[0, 0, 0]);
    pool.offer(elite.clone());
    pool.offer(Entry::new(0, &[0, 0, 1]));
    pool.offer(Entry::new(0, &[0, 1, 0]));
    assert!(
        sorted_keys(&pool).contains(&elite.key),
        "the canonical score/key elite must survive a diversity tie"
    );
}

/// **The law: score remains primary over assignment coverage.**
#[test]
fn coverage_ties_never_admit_a_worse_score() {
    let mut pool = BoundedCandidatePool::new(
        std::num::NonZeroUsize::MIN,
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    pool.offer(Entry::new(0, &[0, 0, 0]));
    pool.offer(Entry::new(7, &[0, 0, 1]));
    let retained = pool.into_sorted().0;
    assert_eq!(retained.len(), 1);
    assert_eq!(retained[0].score, 0);
}
