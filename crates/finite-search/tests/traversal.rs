// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent expectations for the public traversal contract.

use std::convert::Infallible;
use std::ops::ControlFlow;

use constraint_solver_finite_search::{VisitOutcome, VisitReport, visit_assignments};

#[test]
fn visits_ordered_tuples_and_distinguishes_cutoff_from_exhaustion() {
    let expected = [[0, 0], [0, 1], [0, 2], [1, 0], [1, 1], [1, 2]];
    let expected_changes = [0, 1, 1, 0, 1, 1];
    for (limit, count, outcome) in [
        (None, 6_u8, VisitOutcome::Exhausted),
        (Some(6), 6, VisitOutcome::Exhausted),
        (Some(5), 5, VisitOutcome::Cutoff),
        (Some(0), 0, VisitOutcome::Cutoff),
    ] {
        let mut tuples = Vec::new();
        let mut changes = Vec::new();
        let report = visit_assignments(&[2, 3], limit, |tuple, first_changed| {
            tuples.push(tuple.to_vec());
            changes.push(first_changed);
            Ok::<ControlFlow<()>, Infallible>(ControlFlow::Continue(()))
        });
        assert_eq!(
            report,
            Ok(VisitReport {
                visited: u64::from(count),
                outcome
            })
        );
        let prefix = usize::from(count);
        assert_eq!(tuples, expected[..prefix]);
        assert_eq!(changes, expected_changes[..prefix]);
    }
}

#[test]
fn distinguishes_an_empty_product_from_an_empty_axis() {
    let mut tuples = Vec::new();
    let empty_product = visit_assignments(&[], Some(1), |tuple, first_changed| {
        assert_eq!(first_changed, 0);
        tuples.push(tuple.to_vec());
        Ok::<ControlFlow<()>, Infallible>(ControlFlow::Continue(()))
    });
    assert_eq!(tuples, [Vec::<usize>::new()]);
    assert_eq!(
        empty_product,
        Ok(VisitReport {
            visited: 1,
            outcome: VisitOutcome::Exhausted
        })
    );

    let empty_axis = visit_assignments(&[usize::MAX, 0, usize::MAX], Some(0), |_, _| {
        Err::<ControlFlow<()>, _>("visitor called on empty domain")
    });
    assert_eq!(
        empty_axis,
        Ok(VisitReport {
            visited: 0,
            outcome: VisitOutcome::Exhausted
        })
    );
}

#[test]
fn supports_stopping_without_computing_the_product_size() {
    let report = visit_assignments(&[usize::MAX, usize::MAX], Some(1), |tuple, _| {
        Ok::<_, Infallible>(ControlFlow::Break(tuple.to_vec()))
    });
    assert_eq!(
        report,
        Ok(VisitReport {
            visited: 1,
            outcome: VisitOutcome::Stopped(vec![0, 0])
        })
    );
}

#[test]
fn propagates_callback_errors_without_visiting_further_tuples() {
    let mut tuples = Vec::new();
    let report = visit_assignments(&[2, 2], None, |tuple, _| {
        tuples.push(tuple.to_vec());
        if tuple == [0, 1] {
            Err("visitor failed")
        } else {
            Ok(ControlFlow::<()>::Continue(()))
        }
    });
    assert_eq!(report, Err("visitor failed"));
    assert_eq!(tuples, [[0, 0], [0, 1]]);
}

fn recursive_product(axes: &[usize], prefix: &mut Vec<usize>, output: &mut Vec<Vec<usize>>) {
    if let Some((&width, remaining)) = axes.split_first() {
        for ordinal in 0..width {
            prefix.push(ordinal);
            recursive_product(remaining, prefix, output);
            prefix.truncate(prefix.len() - 1);
        }
    } else {
        output.push(prefix.clone());
    }
}

#[test]
fn generated_small_products_agree_with_recursive_oracle() {
    for axis_count in 0..=4 {
        let mut cases = Vec::new();
        recursive_product(&[4; 4][..axis_count], &mut Vec::new(), &mut cases);
        assert_eq!(cases.len(), [1, 4, 16, 64, 256][axis_count]);
        for axes in cases {
            let mut expected = Vec::new();
            recursive_product(&axes, &mut Vec::new(), &mut expected);
            let mut changed_axes = Vec::new();
            if !expected.is_empty() {
                changed_axes.push(0);
            }
            for [before, after] in expected.array_windows() {
                changed_axes.extend(before.iter().zip(after).position(|(old, new)| old != new));
            }
            assert_eq!(changed_axes.len(), expected.len());

            let total = u64::try_from(expected.len()).unwrap_or(u64::MAX);
            for limit in [0, total.saturating_sub(1), total, total + 1] {
                let count = limit.min(total);
                let prefix = usize::try_from(count).unwrap_or(usize::MAX);
                let outcome = if limit < total {
                    VisitOutcome::Cutoff
                } else {
                    VisitOutcome::Exhausted
                };
                let mut tuples = Vec::new();
                let mut changes = Vec::new();
                let report = visit_assignments(&axes, Some(limit), |tuple, first_changed| {
                    tuples.push(tuple.to_vec());
                    changes.push(first_changed);
                    Ok::<ControlFlow<()>, Infallible>(ControlFlow::Continue(()))
                });
                assert_eq!(
                    report,
                    Ok(VisitReport {
                        visited: count,
                        outcome
                    })
                );
                assert_eq!(tuples, expected[..prefix]);
                assert_eq!(changes, changed_axes[..prefix]);
            }
        }
    }
}
