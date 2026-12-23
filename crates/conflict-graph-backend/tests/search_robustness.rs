// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionPoolStatus, CandidateSelectionProblem, CandidateSelectionStatus,
    CpSolveBudget,
};

#[path = "support/mod.rs"]
mod request_support;

#[test]
fn huge_pool_request_does_not_preallocate_for_empty_infeasible_or_one_solution() {
    let requested = NonZeroUsize::new(usize::MAX).expect("usize max is non-zero");
    let empty = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &CandidateSelectionProblem::new("empty"),
        CpSolveBudget::Unbounded,
        requested,
    );
    assert_eq!(empty.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(empty.pool_status(), CandidateSelectionPoolStatus::Exhausted);
    assert_eq!(empty.returned_count(), 1);

    let infeasible = CandidateSelectionProblem::new("infeasible")
        .with_item(CandidateSelectionItem::new(
            "a",
            vec![CandidateSelectionCandidate::new("c0")],
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("a", "c0"),
        ));
    let infeasible_report = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &infeasible,
        CpSolveBudget::Unbounded,
        requested,
    );
    assert_eq!(
        infeasible_report.status(),
        CandidateSelectionStatus::Infeasible
    );
    assert_eq!(infeasible_report.returned_count(), 0);

    let singleton = CandidateSelectionProblem::new("singleton").with_item(
        CandidateSelectionItem::new("a", vec![CandidateSelectionCandidate::new("c0")]),
    );
    let singleton_report = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &singleton,
        CpSolveBudget::Unbounded,
        requested,
    );
    assert_eq!(singleton_report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        singleton_report.pool_status(),
        CandidateSelectionPoolStatus::Exhausted
    );
    assert_eq!(singleton_report.returned_count(), 1);
}

#[test]
fn large_singleton_depth_uses_no_process_stack_recursion() {
    const LARGE_DEPTH: usize = 1_usize << 14;
    let problem = CandidateSelectionProblem::new("large-singleton-depth").with_items(
        (0_usize..LARGE_DEPTH).map(|ordinal| {
            CandidateSelectionItem::new(
                format!("i{ordinal:05}"),
                vec![CandidateSelectionCandidate::new("c0")],
            )
        }),
    );
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.assignment().expect("large assignment").choices.len(),
        LARGE_DEPTH
    );
}

#[test]
fn large_open_k1_restores_in_linear_trail_work() {
    const LARGE_OPEN: usize = 1_usize << 14;
    let problem = CandidateSelectionProblem::new("large-open-k1").with_items(
        (0_usize..LARGE_OPEN).map(|ordinal| {
            CandidateSelectionItem::new(
                format!("i{ordinal:05}"),
                vec![
                    CandidateSelectionCandidate::new("c0"),
                    CandidateSelectionCandidate::new("c1"),
                ],
            )
        }),
    );
    let report = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        NonZeroUsize::MIN,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::SingleCandidate
    );
    assert_eq!(report.returned_count(), 1);
    assert_eq!(
        report
            .solutions()
            .first()
            .expect("large open solution")
            .assignment
            .choices
            .len(),
        LARGE_OPEN
    );
}
