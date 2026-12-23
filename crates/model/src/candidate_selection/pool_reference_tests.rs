// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Straightforward study oracle for the incremental pool implementation.

use super::*;
use proptest::prelude::*;

#[derive(Clone, Debug, Eq, PartialEq)]
struct RefEntry {
    score: i128,
    key: Vec<(usize, usize)>,
    choices: Vec<(usize, usize)>,
}

impl RefEntry {
    fn new(score: i128, key: &[(usize, usize)], choices: &[(usize, usize)]) -> Self {
        Self {
            score,
            key: key.to_vec(),
            choices: choices.to_vec(),
        }
    }
}

impl AssignmentPoolEntry for RefEntry {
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

#[cfg(feature = "retention-study")]
type TestMechanism = AssignmentCoverageStudyMechanism;
#[cfg(not(feature = "retention-study"))]
#[derive(Clone, Copy)]
struct TestMechanism;

fn test_mechanisms() -> &'static [TestMechanism] {
    #[cfg(feature = "retention-study")]
    {
        &[
            AssignmentCoverageStudyMechanism::OriginalReference,
            AssignmentCoverageStudyMechanism::Incremental,
        ]
    }
    #[cfg(not(feature = "retention-study"))]
    {
        &[TestMechanism]
    }
}

fn coverage_pool(
    capacity: usize,
    policy: CandidateSelectionPoolPolicy,
    mechanism: TestMechanism,
) -> BoundedCandidatePool<RefEntry> {
    #[cfg(feature = "retention-study")]
    {
        BoundedCandidatePool::new_for_study(NonZeroUsize::new(capacity).unwrap(), policy, mechanism)
    }
    #[cfg(not(feature = "retention-study"))]
    {
        let TestMechanism = mechanism;
        BoundedCandidatePool::new(NonZeroUsize::new(capacity).unwrap(), policy)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RefCoverage {
    values: usize,
    pairs: usize,
    min_hamming: usize,
    total_hamming: usize,
    canonical: Vec<Vec<(usize, usize)>>,
}

impl Ord for RefCoverage {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.values
            .cmp(&other.values)
            .then_with(|| self.pairs.cmp(&other.pairs))
            .then_with(|| self.min_hamming.cmp(&other.min_hamming))
            .then_with(|| self.total_hamming.cmp(&other.total_hamming))
            .then_with(|| other.canonical.cmp(&self.canonical))
    }
}

impl PartialOrd for RefCoverage {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn coverage(entries: &[RefEntry]) -> RefCoverage {
    let mut values = entries
        .iter()
        .flat_map(|entry| entry.choices.iter().copied())
        .collect::<Vec<_>>();
    values.sort_unstable();
    values.dedup();
    let mut pairs = Vec::new();
    for entry in entries {
        for (left, &(left_item, left_candidate)) in entry.choices.iter().enumerate() {
            for &(right_item, right_candidate) in entry.choices.iter().skip(left + 1) {
                if left_item != right_item {
                    pairs.push((left_item, left_candidate, right_item, right_candidate));
                }
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let mut min_hamming = usize::MAX;
    let mut total_hamming = 0_usize;
    let mut pair_count = 0_usize;
    for (left, first) in entries.iter().enumerate() {
        for second in entries.iter().skip(left + 1) {
            let distance = first
                .choices
                .iter()
                .zip(&second.choices)
                .filter(|(left_choice, right_choice)| left_choice != right_choice)
                .count();
            min_hamming = min_hamming.min(distance);
            total_hamming = total_hamming.saturating_add(distance);
            pair_count += 1;
        }
    }
    let mut canonical = entries
        .iter()
        .map(|entry| entry.key.clone())
        .collect::<Vec<_>>();
    canonical.sort();
    RefCoverage {
        values: values.len(),
        pairs: pairs.len(),
        min_hamming: if pair_count == 0 { 0 } else { min_hamming },
        total_hamming,
        canonical,
    }
}

fn reference_offer(
    entries: &mut Vec<RefEntry>,
    capacity: usize,
    policy: CandidateSelectionPoolPolicy,
    incoming: RefEntry,
) {
    if entries.len() < capacity {
        entries.push(incoming);
        return;
    }
    let cutoff = entries.iter().map(|entry| entry.score).max().unwrap();
    if incoming.score > cutoff {
        return;
    }
    let worst = entries
        .iter()
        .enumerate()
        .max_by(|(_, left), (_, right)| left.score.cmp(&right.score).then(left.key.cmp(&right.key)))
        .map(|(index, _)| index)
        .unwrap();
    if policy == CandidateSelectionPoolPolicy::CanonicalAssignmentOrder || incoming.score != cutoff
    {
        if (incoming.score, &incoming.key) < (entries[worst].score, &entries[worst].key) {
            entries[worst] = incoming;
        }
        return;
    }
    let elite = entries
        .iter()
        .min_by(|left, right| left.score.cmp(&right.score).then(left.key.cmp(&right.key)))
        .unwrap();
    if (incoming.score, &incoming.key) < (elite.score, &elite.key) {
        entries[worst] = incoming;
        return;
    }
    let mut best: Option<(usize, RefCoverage)> = None;
    for evict in 0..entries.len() {
        if entries[evict].score != cutoff {
            continue;
        }
        let protected = entries
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != evict)
            .all(|(_, candidate)| {
                (candidate.score, &candidate.key) >= (entries[evict].score, &entries[evict].key)
            })
            && (incoming.score, &incoming.key) >= (entries[evict].score, &entries[evict].key);
        if protected {
            continue;
        }
        let mut retained = entries.clone();
        retained.remove(evict);
        retained.push(incoming.clone());
        let candidate = coverage(&retained);
        if best
            .as_ref()
            .is_none_or(|(_, current)| candidate > *current)
        {
            best = Some((evict, candidate));
        }
    }
    if best
        .as_ref()
        .is_some_and(|(_, candidate)| *candidate > coverage(entries))
    {
        entries[best.unwrap().0] = incoming;
    }
}

#[test]
fn incremental_scratch_matches_reference_for_irregular_assignments() {
    let offers = [
        RefEntry::new(
            0,
            &[(usize::MAX, 0), (0, 0)],
            &[(usize::MAX, 7), (0, 1), (0, 1)],
        ),
        RefEntry::new(0, &[(1, 1)], &[(1, 2)]),
        RefEntry::new(0, &[(2, 0)], &[(2, 3), (1, 2)]),
        RefEntry::new(0, &[(3, 0)], &[(3, 4), (1, 2), (8, 0)]),
        RefEntry::new(0, &[(4, 0)], &[(4, 5)]),
        RefEntry::new(1, &[(5, 0)], &[(5, 6)]),
    ];
    for mechanism in test_mechanisms() {
        for policy in [
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        ] {
            let mut optimized = coverage_pool(3, policy, *mechanism);
            let mut reference = Vec::new();
            for offer in offers.iter().cloned() {
                optimized.offer(offer.clone());
                reference_offer(&mut reference, 3, policy, offer);
                let (actual, _) = optimized.clone().into_sorted();
                let mut expected = reference.clone();
                expected.sort_by(|left, right| {
                    left.score
                        .cmp(&right.score)
                        .then_with(|| left.key.cmp(&right.key))
                });
                assert_eq!(actual, expected);
            }
        }
    }
}

#[cfg(feature = "retention-study")]
#[test]
fn production_and_study_incremental_retain_the_same_archive_after_each_offer() {
    let offers = [
        RefEntry::new(0, &[(0, 0)], &[(0, 0), (1, 0)]),
        RefEntry::new(0, &[(0, 1)], &[(0, 1), (1, 0)]),
        RefEntry::new(0, &[(0, 2)], &[(0, 2), (1, 1)]),
        RefEntry::new(1, &[(0, 3)], &[(0, 3), (1, 1)]),
        RefEntry::new(0, &[(0, 4)], &[(0, 4), (1, 2)]),
    ];
    for policy in [
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    ] {
        let mut production = BoundedCandidatePool::new(NonZeroUsize::new(2).unwrap(), policy);
        let mut study = BoundedCandidatePool::new_for_study(
            NonZeroUsize::new(2).unwrap(),
            policy,
            AssignmentCoverageStudyMechanism::Incremental,
        );
        for offer in offers.iter().cloned() {
            production.offer(offer.clone());
            study.offer(offer);
            assert_eq!(
                production.clone().into_sorted(),
                study.clone().into_sorted()
            );
        }
    }
}

#[cfg(feature = "retention-study")]
#[test]
fn original_reference_study_retains_the_same_archive_after_each_offer() {
    let offers = [
        RefEntry::new(0, &[(0, 0)], &[(0, 0), (1, 0)]),
        RefEntry::new(0, &[(0, 1)], &[(0, 1), (1, 0)]),
        RefEntry::new(0, &[(0, 2)], &[(0, 2), (1, 1)]),
        RefEntry::new(1, &[(0, 3)], &[(0, 3), (1, 1)]),
        RefEntry::new(0, &[(0, 4)], &[(0, 4), (1, 2)]),
    ];
    let mut reference = BoundedCandidatePool::new_for_study(
        NonZeroUsize::new(2).unwrap(),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
        AssignmentCoverageStudyMechanism::OriginalReference,
    );
    let mut incremental = BoundedCandidatePool::new_for_study(
        NonZeroUsize::new(2).unwrap(),
        CandidateSelectionPoolPolicy::AssignmentCoverage,
        AssignmentCoverageStudyMechanism::Incremental,
    );
    for offer in offers.iter().cloned() {
        reference.offer(offer.clone());
        incremental.offer(offer);
        assert_eq!(
            reference.clone().into_sorted().0,
            incremental.clone().into_sorted().0
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Every offer has the same retained assignment as the independent
    /// reference across arbitrary order, duplicate choices, and score cuts.
    #[test]
fn incremental_scratch_matches_reference_after_each_generated_offer(
        capacity in 1_usize..6,
        scores in prop::collection::vec(-1_i128..3_i128, 1..12),
        choices in prop::collection::vec(
            prop::collection::vec((0_usize..5, 0_usize..5), 0..6),
            1..12,
        ),
        keys in prop::collection::vec(
            prop::collection::vec((0_usize..5, 0_usize..5), 0..6),
            1..12,
        ),
        coverage in any::<bool>(),
    ) {
        let policy = if coverage {
            CandidateSelectionPoolPolicy::AssignmentCoverage
        } else {
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder
        };
        for mechanism in test_mechanisms() {
            let mut optimized = coverage_pool(capacity, policy, *mechanism);
            let mut reference = Vec::new();
            for ((score, choice_list), key) in scores.iter().zip(&choices).zip(&keys) {
                let offer = RefEntry::new(*score, key, choice_list);
                optimized.offer(offer.clone());
                reference_offer(&mut reference, capacity, policy, offer);
                let (actual, _) = optimized.clone().into_sorted();
                let mut expected = reference.clone();
                expected.sort_by(|left, right| {
                    left.score
                        .cmp(&right.score)
                        .then_with(|| left.key.cmp(&right.key))
                });
                prop_assert_eq!(actual, expected);
            }
        }
    }
}

struct CoverageLazyRefusal<'entry> {
    metadata: AssignmentPoolMetadata<'entry>,
    materialized: RefEntry,
}

impl LazyAssignmentPoolEntry for CoverageLazyRefusal<'_> {
    type Entry = RefEntry;

    fn pool_metadata(&self) -> AssignmentPoolMetadata<'_> {
        self.metadata
    }

    fn materialize(self) -> Self::Entry {
        self.materialized
    }
}

fn assert_reference_state(pool: &BoundedCandidatePool<RefEntry>, reference: &[RefEntry]) {
    let (actual, _) = pool.clone().into_sorted();
    let mut expected = reference.to_vec();
    expected.sort_by(|left, right| {
        left.score
            .cmp(&right.score)
            .then_with(|| left.key.cmp(&right.key))
    });
    assert_eq!(actual, expected);
}

#[test]
fn admitted_coverage_lazy_refusals_leave_state_clean_for_each_mismatch() {
    let first = RefEntry::new(0, &[(0, 0), (1, 0)], &[(0, 0), (1, 0)]);
    let second = RefEntry::new(0, &[(0, 0), (1, 1)], &[(0, 0), (1, 1)]);
    let incoming_key = [(0, 1), (1, 1)];
    let incoming_choices = [(0, 1), (1, 1)];
    for mechanism in test_mechanisms() {
        for mismatch in 0_u8..3_u8 {
            let mut pool = coverage_pool(
                2,
                CandidateSelectionPoolPolicy::AssignmentCoverage,
                *mechanism,
            );
            let mut reference = vec![first.clone(), second.clone()];
            pool.offer(first.clone());
            pool.offer(second.clone());
            let before_entries = pool.entries.clone();
            let before_cutoff = pool.cutoff_score;
            let before_replacements = pool.stats().coverage_replacements;
            let materialized = match mismatch {
                0_u8 => RefEntry::new(99, &incoming_key, &incoming_choices),
                1_u8 => RefEntry::new(0, &[(9, 9)], &incoming_choices),
                2_u8 => RefEntry::new(0, &incoming_key, &[(0, 9), (1, 9)]),
                _ => continue,
            };
            let error = pool
                .offer_lazy(CoverageLazyRefusal {
                    metadata: AssignmentPoolMetadata::new(0, &incoming_key, &incoming_choices),
                    materialized,
                })
                .expect_err("admitted lazy mismatch must be rejected");
            assert!(match mismatch {
                0_u8 => matches!(error, PoolRetentionError::ScoreMismatch { .. }),
                1_u8 => matches!(error, PoolRetentionError::CanonicalKeyMismatch { .. }),
                2_u8 => matches!(error, PoolRetentionError::ChoicesMismatch { .. }),
                _ => false,
            });
            assert_eq!(pool.entries, before_entries);
            assert_eq!(pool.cutoff_score, before_cutoff);
            assert_eq!(pool.stats().coverage_replacements, before_replacements);
            assert!(matches!(
                &pool.retention,
                RetentionState::AssignmentCoverage(_)
            ));
            #[cfg(feature = "retention-study")]
            match mechanism {
                AssignmentCoverageStudyMechanism::OriginalReference => {
                    assert!(matches!(
                        pool.retention,
                        RetentionState::AssignmentCoverage(
                            AssignmentCoverageRetention::OriginalReference
                        )
                    ));
                }
                AssignmentCoverageStudyMechanism::Incremental => {
                    if let RetentionState::AssignmentCoverage(
                        AssignmentCoverageRetention::Incremental(scratch),
                    ) = &pool.retention
                    {
                        assert_eq!(scratch.as_ref(), &CoverageScratch::default());
                    }
                }
            }
            #[cfg(not(feature = "retention-study"))]
            if let RetentionState::AssignmentCoverage(AssignmentCoverageRetention::Incremental(
                scratch,
            )) = &pool.retention
            {
                assert_eq!(scratch.as_ref(), &CoverageScratch::default());
            }
            assert_reference_state(&pool, &reference);

            let valid = RefEntry::new(0, &incoming_key, &incoming_choices);
            pool.offer(valid.clone());
            reference_offer(
                &mut reference,
                2,
                CandidateSelectionPoolPolicy::AssignmentCoverage,
                valid,
            );
            assert_reference_state(&pool, &reference);

            let rejected = RefEntry::new(7, &[(8, 8)], &[(8, 8)]);
            let replacements = pool.stats().coverage_replacements;
            pool.offer(rejected.clone());
            reference_offer(
                &mut reference,
                2,
                CandidateSelectionPoolPolicy::AssignmentCoverage,
                rejected,
            );
            assert_eq!(pool.stats().coverage_replacements, replacements);
            assert_reference_state(&pool, &reference);
        }
    }
}
