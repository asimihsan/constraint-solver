// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent laws for canonical full proof under experimental variable order.

#![cfg(feature = "search-study")]
#![expect(
    clippy::expect_used,
    reason = "the laws use checked and bounded fixture requests"
)]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::branching_study::{
    BranchingStrategy, BranchingStudyError, BranchingStudyProof, solve,
};
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest, CandidateSelectionProblem,
    CandidateSelectionSolveRequest, CpSolveBudget, ValidatedCandidateModel,
};

const ARMS: [BranchingStrategy; 5] = [
    BranchingStrategy::Canonical,
    BranchingStrategy::MinimumRemainingValues,
    BranchingStrategy::EffectiveDegree,
    BranchingStrategy::FailureWeightedEffectiveDegree,
    BranchingStrategy::LastConflict,
];

fn pool(capacity: NonZeroUsize) -> CandidateSelectionPoolRequest {
    CandidateSelectionPoolRequest::new(
        capacity,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    )
}

fn request(
    problem: &CandidateSelectionProblem,
    pool: CandidateSelectionPoolRequest,
    budget: CpSolveBudget,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid bounded fixture"))
        .pool(pool)
        .budget(budget)
        .build()
}

fn single(problem: &CandidateSelectionProblem) -> CandidateSelectionSolveRequest {
    request(problem, pool(NonZeroUsize::MIN), CpSolveBudget::Unbounded)
}

fn item(name: &str, width: usize) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        name,
        (0..width)
            .map(|ordinal| CandidateSelectionCandidate::new(format!("v{ordinal:02}")))
            .collect(),
    )
}

fn at(item: &str, ordinal: usize) -> CandidateRef {
    CandidateRef::new(item, format!("v{ordinal:02}"))
}

fn divergence() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("first feasible diverges from rank zero")
        .with_items([item("a", 3), item("b", 2)])
        .with_conflict(CandidateConflict::new(at("a", 0), at("b", 0)))
}

#[test]
fn mrv_first_leaf_does_not_become_the_canonical_answer() {
    let problem = divergence();
    let control = solve(single(&problem), BranchingStrategy::Canonical).expect("control");
    let best = match &control.proof {
        BranchingStudyProof::FrontierOptimal(best) => Some(best),
        BranchingStudyProof::PreparationInfeasible | BranchingStudyProof::FrontierInfeasible => {
            None
        }
    }
    .expect("the control must prove the best of five feasible leaves");
    assert_eq!(control.traversal_work.completed_assignments, 5);
    assert_eq!(
        control.first_feasible.expect("canonical first").assignment,
        best.assignment
    );
    let last_conflict =
        solve(single(&problem), BranchingStrategy::LastConflict).expect("last-conflict full proof");
    assert_eq!(last_conflict.proof, control.proof);
    assert_eq!(
        last_conflict
            .first_feasible
            .expect("canonical fallback")
            .assignment,
        best.assignment
    );
    for strategy in [
        BranchingStrategy::MinimumRemainingValues,
        BranchingStrategy::EffectiveDegree,
        BranchingStrategy::FailureWeightedEffectiveDegree,
    ] {
        let report = solve(single(&problem), strategy).expect("dynamic full proof");
        assert_eq!(report.proof, control.proof);
        assert_eq!(report.traversal_work.completed_assignments, 5);
        let first = report.first_feasible.expect("separate diagnostic");
        assert_ne!(first.assignment, best.assignment);
        assert_eq!(
            first.assignment.choices.get(&at("b", 0).item),
            Some(&at("b", 0).candidate)
        );
        assert!(
            first.branching_cycles < report.traversal_work.branching_cycles,
            "the first leaf is followed by further work"
        );
    }
}

#[test]
fn every_arm_refuses_noncanonical_or_incomplete_requests_before_traversal() {
    let problem = divergence();
    let one = NonZeroUsize::MIN;
    let many = one.saturating_add(1);
    let short = CpSolveBudget::assignment_limit(1);
    for strategy in ARMS {
        for (selection, budget) in [
            (pool(one), short),
            (pool(many), short),
            (pool(many), CpSolveBudget::Unbounded),
            (
                CandidateSelectionPoolRequest::new(
                    one,
                    CandidateSelectionPoolPolicy::AssignmentCoverage,
                ),
                CpSolveBudget::Unbounded,
            ),
        ] {
            let result = solve(request(&problem, selection, budget), strategy);
            assert!(matches!(
                result,
                Err(BranchingStudyError::Request { pool: granted, budget: refused })
                    if granted == selection && refused == budget
            ));
        }
    }
}

#[test]
fn preparation_and_frontier_infeasibility_do_not_fabricate_first_leaves() {
    let removed = at("a", 0);
    let empty = CandidateSelectionProblem::new("no admissible candidate")
        .with_item(item("a", 1))
        .with_conflict(CandidateConflict::new(removed.clone(), removed));
    let mut triangle = CandidateSelectionProblem::new("late triangle contradiction").with_items([
        item("a", 2),
        item("b", 2),
        item("c", 2),
    ]);
    for (left, right) in [("a", "b"), ("a", "c"), ("b", "c")] {
        for ordinal in 0..2 {
            triangle = triangle.with_conflict(CandidateConflict::new(
                at(left, ordinal),
                at(right, ordinal),
            ));
        }
    }
    for strategy in ARMS {
        let preparation = solve(single(&empty), strategy).expect("preparation proof");
        assert_eq!(
            preparation.proof,
            BranchingStudyProof::PreparationInfeasible
        );
        assert_eq!(preparation.first_feasible, None);
        assert_eq!(preparation.traversal_work.completed_assignments, 0);
        let frontier = solve(single(&triangle), strategy).expect("frontier proof");
        assert_eq!(frontier.proof, BranchingStudyProof::FrontierInfeasible);
        assert_eq!(frontier.first_feasible, None);
        assert!(frontier.traversal_work.branching_cycles > 0);
    }
}
