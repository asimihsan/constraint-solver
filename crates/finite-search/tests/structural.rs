// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent graph-prefix and row-order contracts.

#![allow(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "The independent matrix oracle decodes row-major integer edge indexes."
)]

use constraint_solver_finite_search::{
    VisitDecision, VisitOutcome,
    dag::{DagPrefix, DagPrefixError},
    lexicographic::{RowWidthMismatch, compare_rows},
    visit_assignments_with_pruning,
};
use proptest::prelude::*;
use std::cmp::Ordering;

fn cyclic(count: usize, bits: &[usize]) -> bool {
    let mut reach = vec![vec![false; count]; count];
    for (index, &value) in bits.iter().enumerate() {
        if value == 1 {
            let edge = count * count - 1 - index;
            reach[edge / count][edge % count] = true;
        }
    }
    for via in 0..count {
        for from in 0..count {
            for to in 0..count {
                reach[from][to] |= reach[from][via] && reach[via][to];
            }
        }
    }
    (0..count).any(|vertex| reach[vertex][vertex])
}

fn oracle_prefix(count: usize, bits: &[usize]) -> Option<usize> {
    (1..=bits.len()).find(|&prefix| cyclic(count, &bits[..prefix]))
}

#[test]
fn streamed_graphs_match_ordinary_order_and_known_dag_counts() {
    for (count, expected) in [(0, 1), (1, 1), (2, 3), (3, 25), (4, 543)] {
        let width = count * count;
        let mut checker = DagPrefix::new(count).unwrap();
        let mut actual = Vec::new();
        let report = visit_assignments_with_pruning::<(), ()>(&vec![2; width], None, |bits, _| {
            Ok(checker
                .check(bits, || Ok::<(), ()>(()))
                .unwrap()
                .map_or_else(
                    || {
                        actual.push(bits.to_vec());
                        VisitDecision::Continue
                    },
                    VisitDecision::SkipPrefix,
                ))
        })
        .unwrap();
        let ordinary: Vec<_> = (0_usize..(1 << width))
            .map(|ordinal| {
                (0..width)
                    .rev()
                    .map(|bit| (ordinal >> bit) & 1)
                    .collect::<Vec<_>>()
            })
            .filter(|bits| !cyclic(count, bits))
            .collect();
        assert_eq!(
            report.outcome,
            VisitOutcome::Exhausted,
            "stream must exhaust"
        );
        assert_eq!(actual.len(), expected, "known DAG count at scope {count}");
        assert_eq!(
            actual, ordinary,
            "stream must preserve relation ordinal order at scope {count}"
        );
    }
}

proptest! {
    #[test]
    fn prefix_is_the_first_cycle_in_an_independent_matrix(
        (count,bits) in (0_usize..=8).prop_flat_map(|count| {
            (Just(count), prop::collection::vec(0_usize..=1, count*count))
        }),
    ) {
        let mut checker = DagPrefix::new(count).unwrap();
        let actual = checker.check(&bits, || Ok::<(), ()>(())).unwrap();
        prop_assert_eq!(actual, oracle_prefix(count, &bits));
        if let Some(prefix) = actual {
            let mut suffix_changed = bits.clone();
            for bit in &mut suffix_changed[prefix..] { *bit ^= 1; }
            prop_assert!(cyclic(count, &suffix_changed));
        }
    }

    #[test]
    fn row_order_matches_vec_order(
        (left,right) in (0_usize..=24).prop_flat_map(|width| {
            (prop::collection::vec(any::<u64>(), width), prop::collection::vec(any::<u64>(), width))
        }),
    ) {
        let expected = match left.cmp(&right) { Ordering::Less => Some(true), Ordering::Equal => None, Ordering::Greater => Some(false) };
        prop_assert_eq!(compare_rows(&left, &right), Ok(expected));
    }
}

#[test]
fn validates_digits_even_after_an_earlier_cycle_and_reuses_after_interruption() {
    let mut checker = DagPrefix::new(2).unwrap();
    assert_eq!(
        checker.check(&[1], || Ok::<(), ()>(())),
        Err(DagPrefixError::Length {
            expected: 4,
            actual: 1
        }),
        "shape check"
    );
    assert_eq!(
        checker.check(&[1, 0, 0, 2], || Ok::<(), ()>(())),
        Err(DagPrefixError::Digit { index: 3, value: 2 }),
        "invalid suffix must not be hidden by first self edge"
    );
    let acyclic = [0, 1, 0, 0];
    let mut full_work = 0_usize;
    assert_eq!(
        checker.check(&acyclic, || {
            full_work += 1;
            Ok::<(), ()>(())
        }),
        Ok(None),
        "measure complete call"
    );
    for cutoff in 0..full_work {
        let mut remaining = cutoff;
        assert_eq!(
            checker.check(&acyclic, || {
                if remaining == 0 {
                    Err(())
                } else {
                    remaining -= 1;
                    Ok(())
                }
            }),
            Err(DagPrefixError::Charge(())),
            "cutoff {cutoff}"
        );
        assert_eq!(
            checker.check(&acyclic, || Ok::<(), ()>(())),
            Ok(None),
            "reuse resets interrupted closure"
        );
        assert_eq!(
            checker.check(&[0, 0, 1, 0], || Ok::<(), ()>(())),
            Ok(None),
            "reuse resets a completed closure"
        );
    }
}

#[test]
fn rows_distinguish_equality_first_difference_and_mismatched_widths() {
    assert_eq!(compare_rows::<u64>(&[], &[]), Ok(None), "empty equal rows");
    assert_eq!(
        compare_rows::<u64>(&[3, 4], &[3, 4]),
        Ok(None),
        "equal nonempty rows"
    );
    assert_eq!(
        compare_rows::<u64>(&[3, 4, 9], &[3, 5, 0]),
        Ok(Some(true)),
        "first difference controls order"
    );
    assert_eq!(
        compare_rows::<u64>(&[3, 5, 0], &[3, 4, 9]),
        Ok(Some(false)),
        "reverse order"
    );
    assert_eq!(
        compare_rows::<u64>(&[1], &[1, 2]),
        Err(RowWidthMismatch { left: 1, right: 2 }),
        "mismatched widths reject"
    );
}
