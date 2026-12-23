// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Entry {
    score: i128,
    key: Vec<(usize, usize)>,
    choices: Vec<(usize, usize)>,
}

impl Entry {
    fn new(score: i128, choices: &[(usize, usize)]) -> Self {
        let mut key = choices.to_vec();
        key.sort_unstable();
        Self {
            score,
            choices: key.clone(),
            key,
        }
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
        &self.choices
    }
}

#[derive(Clone)]
struct CountedEntry {
    entry: Entry,
    score_reads: std::rc::Rc<std::cell::Cell<usize>>,
    key_reads: std::rc::Rc<std::cell::Cell<usize>>,
}

impl AssignmentPoolEntry for CountedEntry {
    fn pool_score(&self) -> i128 {
        self.score_reads.set(self.score_reads.get() + 1);
        self.entry.score
    }

    fn pool_canonical_key(&self) -> &[(usize, usize)] {
        self.key_reads.set(self.key_reads.get() + 1);
        &self.entry.key
    }

    fn pool_choices(&self) -> &[(usize, usize)] {
        &self.entry.choices
    }
}

struct TestLazyOffer<'entry> {
    score: i128,
    canonical: &'entry [(usize, usize)],
    choices: &'entry [(usize, usize)],
    metadata_reads: &'entry std::cell::Cell<usize>,
    materialized: &'entry std::cell::Cell<usize>,
}

impl LazyAssignmentPoolEntry for TestLazyOffer<'_> {
    type Entry = Entry;

    fn pool_metadata(&self) -> AssignmentPoolMetadata<'_> {
        self.metadata_reads.set(self.metadata_reads.get() + 1);
        AssignmentPoolMetadata::new(self.score, self.canonical, self.choices)
    }

    fn materialize(self) -> Self::Entry {
        self.materialized.set(self.materialized.get() + 1);
        Entry::new(self.score, self.choices)
    }
}

struct MismatchOffer<'entry> {
    metadata: AssignmentPoolMetadata<'entry>,
    materialized: Entry,
}

impl LazyAssignmentPoolEntry for MismatchOffer<'_> {
    type Entry = Entry;

    fn pool_metadata(&self) -> AssignmentPoolMetadata<'_> {
        self.metadata
    }

    fn materialize(self) -> Self::Entry {
        self.materialized
    }
}

fn keys(pool: BoundedCandidatePool<Entry>) -> Vec<Vec<(usize, usize)>> {
    pool.into_sorted()
        .0
        .into_iter()
        .map(|entry| entry.key)
        .collect()
}

#[test]
fn canonical_policy_preserves_score_and_canonical_elite() {
    let mut pool = BoundedCandidatePool::new(
        NonZeroUsize::new(2).unwrap(),
        CandidateSelectionPoolPolicy::default(),
    );
    pool.offer(Entry::new(0, &[(0, 0), (1, 0)]));
    pool.offer(Entry::new(0, &[(0, 1), (1, 0)]));
    pool.offer(Entry::new(1, &[(0, 0), (1, 1)]));
    assert_eq!(keys(pool), vec![vec![(0, 0), (1, 0)], vec![(0, 1), (1, 0)]]);
}

#[test]
fn coverage_policy_retains_late_choice_without_admitting_worse_score() {
    let mut pool = BoundedCandidatePool::new(
        NonZeroUsize::new(2).unwrap(),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    pool.offer(Entry::new(0, &[(0, 0), (1, 0), (2, 0)]));
    pool.offer(Entry::new(0, &[(0, 0), (1, 1), (2, 0)]));
    pool.offer(Entry::new(0, &[(0, 1), (1, 1), (2, 1)]));
    pool.offer(Entry::new(7, &[(0, 1), (1, 1), (2, 1)]));
    assert_eq!(
        keys(pool),
        vec![vec![(0, 0), (1, 0), (2, 0)], vec![(0, 1), (1, 1), (2, 1)]]
    );
}

#[test]
fn coverage_admits_a_new_canonical_elite_before_diversity_ties() {
    let mut pool = BoundedCandidatePool::new(
        NonZeroUsize::new(2).unwrap(),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    pool.offer(Entry::new(0, &[(0, 0), (1, 1)]));
    pool.offer(Entry::new(0, &[(0, 1), (1, 0)]));
    // The distinct canonical keys are deliberately [01, 10], then [00].
    // Coverage is allowed to choose among tied non-elites, never to reject
    // the incoming canonical elite.
    pool.offer(Entry::new(0, &[(0, 0), (1, 0)]));
    let retained = keys(pool);
    assert!(retained.contains(&vec![(0, 0), (1, 0)]));
    assert_eq!(retained.len(), 2);
}

#[test]
fn coverage_replacement_counter_counts_only_admitted_ties() {
    let mut accepted = BoundedCandidatePool::new(
        NonZeroUsize::new(2).unwrap(),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    accepted.offer(Entry::new(0, &[(0, 0), (1, 0)]));
    accepted.offer(Entry::new(0, &[(0, 0), (1, 1)]));
    accepted.offer(Entry::new(0, &[(0, 1), (1, 1)]));
    assert_eq!(accepted.len(), 2);
    assert_eq!(accepted.stats().coverage_replacements, 1);
    // The optimized retainer computes the retained pair and both incoming
    // pairs once for the offer, then reuses those cells for every eviction.
    assert_eq!(accepted.stats().hamming_evaluations, 3);
    assert_eq!(accepted.stats().hamming_coordinates, 6);

    let mut single = BoundedCandidatePool::new(
        NonZeroUsize::MIN,
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    single.offer(Entry::new(0, &[(0, 0), (1, 0)]));
    single.offer(Entry::new(0, &[(0, 1), (1, 1)]));
    assert_eq!(single.len(), 1);
    assert_eq!(single.stats().coverage_replacements, 0);
    assert_eq!(single.stats().hamming_evaluations, 0);
    assert_eq!(single.stats().hamming_coordinates, 0);
}

#[test]
fn typed_lazy_offer_does_not_materialize_rejected_entries() {
    let mut pool = BoundedCandidatePool::new(
        NonZeroUsize::MIN,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    );
    let choices = [(0, 0), (1, 0), (2, 0)];
    let metadata_reads = std::cell::Cell::new(0);
    let materialized = std::cell::Cell::new(0);
    pool.offer_lazy(TestLazyOffer {
        score: 0,
        canonical: &choices,
        choices: &choices,
        metadata_reads: &metadata_reads,
        materialized: &materialized,
    })
    .expect("accepted lazy offer matches its metadata");
    let rejected = [(0, 1), (1, 1), (2, 1)];
    pool.offer_lazy(TestLazyOffer {
        score: 0,
        canonical: &rejected,
        choices: &choices,
        metadata_reads: &metadata_reads,
        materialized: &materialized,
    })
    .expect("rejected lazy offer has no materialization error");
    assert_eq!(materialized.get(), 1);
    assert_eq!(metadata_reads.get(), 2, "one metadata read per offer");
    assert_eq!(pool.len(), 1);
}

#[test]
fn canonical_rejection_reads_one_maintained_cutoff_not_the_archive() {
    let score_reads = std::rc::Rc::new(std::cell::Cell::new(0));
    let key_reads = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut pool = BoundedCandidatePool::new(
        NonZeroUsize::new(64).unwrap(),
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    );
    for key in 0..64 {
        pool.offer(CountedEntry {
            entry: Entry::new(0, &[(0, key)]),
            score_reads: std::rc::Rc::clone(&score_reads),
            key_reads: std::rc::Rc::clone(&key_reads),
        });
    }
    score_reads.set(0);
    pool.offer(CountedEntry {
        entry: Entry::new(0, &[(0, 65)]),
        score_reads: std::rc::Rc::clone(&score_reads),
        key_reads: std::rc::Rc::clone(&key_reads),
    });
    assert!(
        score_reads.get() <= 2,
        "maintained cutoff and worst entry should avoid an O(K) scan, got {} reads",
        score_reads.get()
    );
}

#[test]
fn canonical_comparison_reads_assignment_keys_only_when_scores_tie() {
    let score_reads = std::rc::Rc::new(std::cell::Cell::new(0));
    let key_reads = std::rc::Rc::new(std::cell::Cell::new(0));
    let make = |score, candidate| CountedEntry {
        entry: Entry::new(score, &[(0, candidate)]),
        score_reads: std::rc::Rc::clone(&score_reads),
        key_reads: std::rc::Rc::clone(&key_reads),
    };
    let better_score = make(0, 2);
    let worse_score = make(1, 1);
    assert!(super::compare_canonical(&better_score, &worse_score).is_lt());
    assert_eq!(key_reads.get(), 0);
    let better_tie = make(0, 1);
    assert!(super::compare_canonical(&better_score, &better_tie).is_gt());
    assert_eq!(key_reads.get(), 2);
}

#[test]
fn lazy_offer_rejects_score_key_and_choice_mismatches_without_mutation() {
    let score_key = [(0, 0)];
    let choices = [(0, 0)];
    let retained = Entry::new(5, &[(0, 2)]);
    let mut score_pool = BoundedCandidatePool::new(
        NonZeroUsize::MIN,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    );
    score_pool.offer(retained.clone());
    let score_error = score_pool
        .offer_lazy(MismatchOffer {
            metadata: AssignmentPoolMetadata::new(0, &score_key, &choices),
            materialized: Entry {
                score: 100,
                key: score_key.to_vec(),
                choices: choices.to_vec(),
            },
        })
        .expect_err("score mismatch must be typed");
    assert!(matches!(
        score_error,
        PoolRetentionError::ScoreMismatch { .. }
    ));
    assert_eq!(score_pool.into_sorted().0, vec![retained.clone()]);

    let mut key_pool = BoundedCandidatePool::new(
        NonZeroUsize::MIN,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    );
    key_pool.offer(retained.clone());
    let key_error = key_pool
        .offer_lazy(MismatchOffer {
            metadata: AssignmentPoolMetadata::new(0, &score_key, &choices),
            materialized: Entry {
                score: 0,
                key: vec![(0, 1)],
                choices: choices.to_vec(),
            },
        })
        .expect_err("canonical-key mismatch must be typed");
    assert!(matches!(
        key_error,
        PoolRetentionError::CanonicalKeyMismatch { .. }
    ));
    assert_eq!(key_pool.into_sorted().0, vec![retained.clone()]);

    let mut choices_pool = BoundedCandidatePool::new(
        NonZeroUsize::MIN,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    );
    choices_pool.offer(retained.clone());
    let choices_error = choices_pool
        .offer_lazy(MismatchOffer {
            metadata: AssignmentPoolMetadata::new(0, &score_key, &choices),
            materialized: Entry {
                score: 0,
                key: score_key.to_vec(),
                choices: vec![(0, 1)],
            },
        })
        .expect_err("choices mismatch must be typed");
    assert!(matches!(
        choices_error,
        PoolRetentionError::ChoicesMismatch { .. }
    ));
    assert_eq!(choices_pool.into_sorted().0, vec![retained]);
}

#[test]
fn very_large_capacity_does_not_reserve_or_panic_on_tiny_model() {
    let mut pool = BoundedCandidatePool::new(
        NonZeroUsize::MAX,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    );
    pool.offer(Entry::new(0, &[(0, 0)]));
    assert_eq!(pool.len(), 1);
    assert_eq!(keys(pool), vec![vec![(0, 0)]]);
}

#[test]
fn coverage_is_bounded_by_capacity_and_reports_work() {
    let mut pool = BoundedCandidatePool::new(
        NonZeroUsize::MIN,
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    for candidate in 0..32 {
        pool.offer(Entry::new(0, &[(0, candidate), (1, candidate & 1)]));
        assert!(pool.len() <= 1);
    }
    let stats = pool.stats();
    assert!(stats.comparisons > 0);
    assert!(stats.eviction_evaluations > 0);
}

#[test]
fn coverage_scratch_is_empty_after_each_offer() {
    let mut pool = BoundedCandidatePool::new(
        NonZeroUsize::new(2).unwrap(),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    pool.offer(Entry::new(0, &[(0, 0), (1, 0)]));
    pool.offer(Entry::new(0, &[(0, 1), (1, 1)]));
    pool.offer(Entry::new(0, &[(0, 2), (1, 2)]));
    assert!(
        matches!(&pool.retention, RetentionState::AssignmentCoverage(_)),
        "coverage policy must carry coverage scratch"
    );
    if let RetentionState::AssignmentCoverage(AssignmentCoverageRetention::Incremental(scratch)) =
        &pool.retention
    {
        assert_eq!(scratch.as_ref(), &CoverageScratch::default());
    }
}
