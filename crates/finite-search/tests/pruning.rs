// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Differential checks against a materialized recursive product.

use std::convert::Infallible;

use constraint_solver_finite_search::{
    PrunedVisitError, VisitDecision, VisitOutcome, VisitReport, visit_assignments_with_pruning,
};
use proptest::prelude::*;

type Report = Result<VisitReport<u8>, PrunedVisitError<u8>>;
type Decision = Result<VisitDecision<u8>, u8>;
type Deliveries = Vec<(Vec<usize>, usize)>;

fn product(axes: &[usize]) -> Vec<Vec<usize>> {
    let Some((&width, rest)) = axes.split_first() else {
        return vec![Vec::new()];
    };
    let suffixes = product(rest);
    (0..width)
        .flat_map(|ordinal| {
            suffixes.iter().map(move |suffix| {
                std::iter::once(ordinal)
                    .chain(suffix.iter().copied())
                    .collect()
            })
        })
        .collect()
}

fn oracle(axes: &[usize], limit: Option<u64>, script: &[Decision]) -> (Report, Deliveries) {
    let tuples = product(axes);
    let mut previous = None::<&[usize]>;
    let mut delivered = Vec::new();
    let mut visited = 0_u64;
    let mut cursor = 0;
    let mut steps = script.iter().copied();
    while let Some(tuple) = tuples.get(cursor) {
        if Some(visited) == limit {
            return (
                Ok(VisitReport {
                    visited,
                    outcome: VisitOutcome::Cutoff,
                }),
                delivered,
            );
        }
        let changed = previous
            .and_then(|before| before.iter().zip(tuple).position(|(old, new)| old != new))
            .unwrap_or(0);
        previous = Some(tuple);
        delivered.push((tuple.clone(), changed));
        visited += 1;
        cursor += 1;
        match steps.next().unwrap_or(Ok(VisitDecision::Continue)) {
            Err(error) => return (Err(PrunedVisitError::Visitor(error)), delivered),
            Ok(VisitDecision::Continue) => {}
            Ok(VisitDecision::Stop(value)) => {
                return (
                    Ok(VisitReport {
                        visited,
                        outcome: VisitOutcome::Stopped(value),
                    }),
                    delivered,
                );
            }
            Ok(VisitDecision::SkipPrefix(len)) => {
                if len > axes.len() {
                    return (
                        Err(PrunedVisitError::InvalidPrefix {
                            len,
                            arity: axes.len(),
                        }),
                        delivered,
                    );
                }
                cursor += tuples[cursor..]
                    .iter()
                    .take_while(|candidate| candidate.starts_with(&tuple[..len]))
                    .count();
            }
        }
    }
    (
        Ok(VisitReport {
            visited,
            outcome: VisitOutcome::Exhausted,
        }),
        delivered,
    )
}

fn decisions(arity: usize) -> impl Strategy<Value = Decision> {
    prop_oneof![
        8 => Just(Ok(VisitDecision::Continue)),
        6 => (0..=arity).prop_map(|len| Ok(VisitDecision::SkipPrefix(len))),
        1 => any::<u8>().prop_map(|value| Ok(VisitDecision::Stop(value))),
        1 => any::<u8>().prop_map(Err),
        1 => Just(Ok(VisitDecision::SkipPrefix(arity + 1))),
    ]
}

proptest! {
    #[test]
    fn pruning_agrees_with_recursive_product(
        (axes, script) in prop::collection::vec(prop_oneof![1 => Just(0), 6 => 1_usize..4], 0..6)
            .prop_flat_map(|axes| {
                let choices = decisions(axes.len());
                (Just(axes), prop::collection::vec(choices, 0..20))
            }),
        limit in prop::option::of(0_u64..30),
    ) {
        let (expected, deliveries) = oracle(&axes, limit, &script);
        let mut actual = Vec::new();
        let mut steps = script.into_iter();
        let report = visit_assignments_with_pruning(&axes, limit, |tuple, changed| {
            actual.push((tuple.to_vec(), changed));
            steps.next().unwrap_or(Ok(VisitDecision::Continue))
        });
        prop_assert_eq!(report, expected);
        prop_assert_eq!(actual, deliveries);
    }
}

#[test]
fn skips_huge_subtrees_without_sizing_the_product() {
    let mut visited = Vec::new();
    let report =
        visit_assignments_with_pruning(&[2, usize::MAX, usize::MAX], Some(2), |tuple, changed| {
            visited.push((tuple.to_vec(), changed));
            Ok::<VisitDecision<()>, Infallible>(VisitDecision::SkipPrefix(1))
        });
    assert_eq!(visited, [(vec![0, 0, 0], 0), (vec![1, 0, 0], 0)]);
    assert_eq!(
        report,
        Ok(VisitReport {
            visited: 2,
            outcome: VisitOutcome::Exhausted
        })
    );
}
