// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The component merge produces the same canonical prefix as ordered whole-model enumeration.

#![cfg(feature = "search-study")]
#![allow(
    missing_docs,
    clippy::expect_used,
    reason = "integration test fixtures must validate"
)]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend,
    component_prefix_study::{
        ComponentPrefixError, ComponentPrefixMeasurement, ComponentPrefixStop,
        solve_component_prefix_for_study,
    },
};
use constraint_solver_model::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionBackend as _,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolPolicy,
    CandidateSelectionPoolRequest, CandidateSelectionProblem, CandidateSelectionSolveRequest,
    CpSolveBudget, SmallCandidateSelectionBackend, ValidatedCandidateModel,
    check_candidate_selection_assignment,
};
use proptest::prelude::*;

fn problem(widths: &[usize]) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("component-prefix-law").with_items(
        widths.iter().enumerate().map(|(item, width)| {
            CandidateSelectionItem::new(
                format!("i{item}"),
                (0..*width)
                    .map(|candidate| CandidateSelectionCandidate::new(format!("c{candidate}")))
                    .collect(),
            )
        }),
    )
}

fn conflict(
    left: usize,
    left_candidate: usize,
    right: usize,
    right_candidate: usize,
) -> CandidateConflict {
    CandidateConflict::new(
        CandidateRef::new(format!("i{left}"), format!("c{left_candidate}")),
        CandidateRef::new(format!("i{right}"), format!("c{right_candidate}")),
    )
}

fn request(
    problem: &CandidateSelectionProblem,
    capacity: NonZeroUsize,
    budget: CpSolveBudget,
    policy: CandidateSelectionPoolPolicy,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid generated problem"))
        .budget(budget)
        .pool(CandidateSelectionPoolRequest::new(capacity, policy))
        .build()
}

fn canonical_request(
    problem: &CandidateSelectionProblem,
    capacity: NonZeroUsize,
) -> CandidateSelectionSolveRequest {
    request(
        problem,
        capacity,
        CpSolveBudget::Unbounded,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    )
}

fn merged(
    problem: &CandidateSelectionProblem,
    capacity: NonZeroUsize,
) -> ComponentPrefixMeasurement {
    solve_component_prefix_for_study(canonical_request(problem, capacity))
        .expect("supported component study request")
}

#[test]
fn global_item_order_interleaves_components() {
    let problem = problem(&[2, 2, 2]).with_conflict(conflict(0, 1, 2, 1));
    let report = merged(&problem, NonZeroUsize::new(3).expect("three"));
    let keys = report
        .assignments
        .iter()
        .map(|assignment| {
            assignment
                .choices
                .values()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            vec!["c0", "c0", "c0"],
            vec!["c0", "c0", "c1"],
            vec!["c0", "c1", "c0"]
        ]
    );
    assert_eq!(report.stop, ComponentPrefixStop::OmittedAssignment);
    assert_eq!(report.merge_work.heap_pops, 4);
}

#[test]
fn huge_capacity_exhausts_small_product_once_and_empty_product_has_one_assignment() {
    let independent = problem(&[2, 2, 2]);
    let exhaustive = merged(&independent, NonZeroUsize::MAX);
    assert_eq!(exhaustive.assignments.len(), 8);
    assert_eq!(exhaustive.merge_work.heap_pushes, 8);
    assert_eq!(exhaustive.merge_work.heap_pops, 8);
    assert_eq!(exhaustive.stop, ComponentPrefixStop::Exhausted);
    let exact = merged(&independent, NonZeroUsize::new(8).expect("eight"));
    assert_eq!(exact, exhaustive);

    let empty = merged(&problem(&[]), NonZeroUsize::MAX);
    assert_eq!(empty.assignments.len(), 1);
    assert!(empty.assignments[0].choices.is_empty());
    assert_eq!(empty.local_work, []);
    assert_eq!(empty.stop, ComponentPrefixStop::Exhausted);
}

#[test]
fn an_infeasible_component_empties_the_global_product() {
    let problem = problem(&[2, 1, 2]).with_conflict(conflict(1, 0, 1, 0));
    let outcome = merged(&problem, NonZeroUsize::MAX);
    assert_eq!(outcome.assignments, []);
    assert_eq!(outcome.merge_work.heap_pops, 0);
    assert_eq!(outcome.stop, ComponentPrefixStop::Exhausted);
    assert_eq!(outcome.local_work[1].completed_assignments, 0);
}

#[test]
fn first_result_never_requests_a_second_local_leaf() {
    let problem = problem(&[2, 2, 2]);
    let outcome = merged(&problem, NonZeroUsize::MIN);
    assert_eq!(outcome.assignments.len(), 1);
    assert_eq!(outcome.stop, ComponentPrefixStop::FirstAssignment);
    assert_eq!(outcome.merge_work.successor_requests, 0);
    assert!(
        outcome
            .local_work
            .iter()
            .all(|work| work.completed_assignments == 1)
    );
}

#[test]
fn rejects_costs_coverage_and_bounded_requests() {
    let problem = problem(&[2, 2]);
    let batch = NonZeroUsize::new(2).expect("two");
    assert!(matches!(
        solve_component_prefix_for_study(request(
            &problem,
            batch,
            CpSolveBudget::assignment_limit(2),
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        )),
        Err(ComponentPrefixError::Budget { .. })
    ));
    assert!(matches!(
        solve_component_prefix_for_study(request(
            &problem,
            batch,
            CpSolveBudget::Unbounded,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        )),
        Err(ComponentPrefixError::Policy { .. })
    ));
    let scored = problem.with_cost(CandidateCost::new(
        CandidateRef::new("i0", "c0"),
        "cost",
        1,
        1,
        "candidate cost",
    ));
    assert!(matches!(
        solve_component_prefix_for_study(canonical_request(&scored, batch)),
        Err(ComponentPrefixError::Objective {
            unary: 1,
            tuples: 0
        })
    ));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn generated_components_match_exhaustive_order_work_and_permutation(
        widths in prop::collection::vec(1_usize..4, 0..7),
        exclusions in prop::collection::vec((0_usize..6, 0_usize..6, 0_usize..3, 0_usize..3), 0..18),
        raw_capacity in 1_usize..13,
    ) {
        let mut problem = problem(&widths);
        for (left, right, left_candidate, right_candidate) in exclusions {
            let Some(&left_width) = widths.get(left) else { continue; };
            let Some(&right_width) = widths.get(right) else { continue; };
            if left.abs_diff(right).is_multiple_of(3) && left_candidate < left_width && right_candidate < right_width {
                problem = problem.with_conflict(conflict(left, left_candidate, right, right_candidate));
            }
        }
        let full = NonZeroUsize::new(widths.iter().product()).expect("nonempty product");
        let requested = NonZeroUsize::new(raw_capacity).expect("nonzero request");
        let oracle = SmallCandidateSelectionBackend
            .solve_request(canonical_request(&problem, full))
            .into_pool_report();
        let oracle_assignments = oracle.solutions().iter()
            .take(requested.get()).map(|solution| &solution.assignment).collect::<Vec<_>>();
        let baseline = ConflictGraphCandidateSelectionBackend
            .solve_request(canonical_request(&problem, requested))
            .into_pool_report();
        let baseline_assignments = baseline.solutions().iter()
            .map(|solution| &solution.assignment).collect::<Vec<_>>();
        let outcome = merged(&problem, requested);
        let actual = outcome.assignments.iter().collect::<Vec<_>>();
        prop_assert_eq!(&actual, &oracle_assignments);
        prop_assert_eq!(&actual, &baseline_assignments);
        let observed = u64::try_from(baseline.observed_count()).expect("bounded generator");
        prop_assert_eq!(outcome.merge_work.heap_pops, observed);
        let expected_stop = if requested == NonZeroUsize::MIN && observed == 1 {
            ComponentPrefixStop::FirstAssignment
        } else if oracle.solutions().len() > requested.get() {
            ComponentPrefixStop::OmittedAssignment
        } else {
            ComponentPrefixStop::Exhausted
        };
        prop_assert_eq!(outcome.stop, expected_stop);

        for assignment in &outcome.assignments {
            let checked = check_candidate_selection_assignment(&problem, assignment, "component law");
            prop_assert!(checked.valid, "invalid whole-model assignment: {:?}", checked.failures);
        }
        problem.items.reverse();
        for item in &mut problem.items {
            item.candidates.reverse();
        }
        problem.conflicts.reverse();
        for conflict in &mut problem.conflicts {
            std::mem::swap(&mut conflict.left, &mut conflict.right);
        }
        let permutation = merged(&problem, requested);
        prop_assert_eq!(outcome, permutation);
    }
}
