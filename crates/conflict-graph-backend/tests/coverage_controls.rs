// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "laws require valid models and non-zero request sizes"
)]
#![allow(
    clippy::wildcard_enum_match_arm,
    reason = "the work helper intentionally extracts one evidence variant"
)]
#![cfg(not(target_arch = "wasm32"))]

//! Coverage controls on a generic five-item choice problem.

use std::collections::BTreeSet;
use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionBackend, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionPoolPolicy, CandidateSelectionPoolReport,
    CandidateSelectionProblem, CandidateSelectionSearchWork, CandidateSelectionSolution,
    CandidateSelectionSolveRequest, CandidateSelectionStatus, CpSolveBudget,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
};
use proptest::prelude::*;

fn late_coupled_choice_problem() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("anonymous-five-item-late-choice");
    for item in 0_usize..5_usize {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("i{item}"),
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    // Keep one hard-feasibility check in the witness while leaving the late
    // (i0=c1, i1=c1) coupled choice feasible.
    problem.with_conflict(CandidateConflict::new(
        CandidateRef::new("i3", "c1"),
        CandidateRef::new("i4", "c1"),
    ))
}

fn solve(
    backend: &dyn CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    capacity: NonZeroUsize,
    policy: CandidateSelectionPoolPolicy,
) -> CandidateSelectionPoolReport {
    backend
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid fixture model"))
                .budget(budget)
                .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
                    capacity, policy,
                ))
                .build(),
        )
        .into_pool_report()
}

fn work(report: &CandidateSelectionPoolReport) -> CandidateSelectionSearchWork {
    report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(*work),
            _ => None,
        })
        .expect("supported backend publishes search work")
}

fn has_choice(solution: &CandidateSelectionSolution, item: &str, candidate: &str) -> bool {
    solution
        .assignment
        .get(item)
        .is_some_and(|value| value.as_str() == candidate)
}

type ChoicePair = ((String, String), (String, String));

fn pair_coverage(report: &CandidateSelectionPoolReport) -> BTreeSet<ChoicePair> {
    let mut pairs = BTreeSet::new();
    for solution in report.solutions() {
        let choices = solution
            .assignment
            .choices
            .iter()
            .map(|(item, candidate)| (item.as_str().to_owned(), candidate.as_str().to_owned()))
            .collect::<Vec<_>>();
        for (index, left) in choices.iter().enumerate() {
            for right in choices.iter().skip(index + 1) {
                pairs.insert((left.clone(), right.clone()));
            }
        }
    }
    pairs
}

fn assert_deterministic(
    first: &CandidateSelectionPoolReport,
    repeated: &CandidateSelectionPoolReport,
) {
    assert_eq!(
        first.problem(),
        repeated.problem(),
        "problem identity differs"
    );
    assert_eq!(
        first.backend(),
        repeated.backend(),
        "backend identity differs"
    );
    assert_eq!(first.status(), repeated.status(), "solve status differs");
    assert_eq!(
        first.pool_status(),
        repeated.pool_status(),
        "pool status differs"
    );
    assert_eq!(
        first.requested_count(),
        repeated.requested_count(),
        "requested count differs"
    );
    assert_eq!(
        first.returned_count(),
        repeated.returned_count(),
        "returned count differs"
    );
    assert_eq!(
        first.observed_count(),
        repeated.observed_count(),
        "observed count differs"
    );
    assert_eq!(
        first.deduplicated_count(),
        repeated.deduplicated_count(),
        "deduplicated count differs"
    );
    assert_eq!(
        first.assignments_visited(),
        repeated.assignments_visited(),
        "assignments-visited count differs"
    );
    assert_eq!(first.solutions(), repeated.solutions(), "solutions differ");
    assert_eq!(
        first.evidence(),
        repeated.evidence(),
        "typed evidence differs"
    );
    assert_eq!(work(first), work(repeated), "search work differs");
}

fn bounded_prefix_holds(backend: &dyn CandidateSelectionBackend, limit: u64) -> bool {
    let problem = late_coupled_choice_problem();
    let capacity = NonZeroUsize::new(8).expect("eight");
    let budget = CpSolveBudget::AssignmentLimit(NonZeroU64::new(limit).expect("positive"));
    let first = solve(
        backend,
        &problem,
        budget,
        capacity,
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    let repeated = solve(
        backend,
        &problem,
        budget,
        capacity,
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    assert_deterministic(&first, &repeated);
    let completed = work(&first).completed_assignments;
    completed <= limit
        && (matches!(first.status(), CandidateSelectionStatus::Optimal) || completed == limit)
}

#[test]
fn five_item_k8_coverage_retains_late_coupled_choice() {
    let problem = late_coupled_choice_problem();
    let capacity = NonZeroUsize::new(8).expect("eight");
    let canonical = solve(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        capacity,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    );
    let covered = solve(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        capacity,
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    let graph_covered = solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        capacity,
        CandidateSelectionPoolPolicy::AssignmentCoverage,
    );
    assert_eq!(canonical.returned_count(), 8);
    assert_eq!(covered.returned_count(), 8);
    assert_eq!(canonical.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(covered.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(covered.solutions(), graph_covered.solutions());
    assert_eq!(covered.pool_status(), graph_covered.pool_status());
    assert!(
        covered
            .solutions()
            .iter()
            .all(|solution| solution.score == canonical.solutions()[0].score)
    );
    assert!(covered.evidence().iter().any(|evidence| matches!(
        evidence,
        constraint_solver_model::BackendEvidence::CandidateSelectionPoolRequest {
            request,
            ..
        } if request.policy() == CandidateSelectionPoolPolicy::AssignmentCoverage
    )));
    assert_eq!(canonical.solutions()[0].score, covered.solutions()[0].score);
    assert!(canonical.solutions().iter().all(|solution| {
        !(has_choice(solution, "i0", "c1") && has_choice(solution, "i1", "c1"))
    }));
    assert!(
        covered.solutions().iter().any(|solution| {
            has_choice(solution, "i0", "c1") && has_choice(solution, "i1", "c1")
        })
    );
    assert!(pair_coverage(&covered).len() > pair_coverage(&canonical).len());
    for solution in covered.solutions() {
        assert!(!(has_choice(solution, "i3", "c1") && has_choice(solution, "i4", "c1")));
    }
}

#[test]
fn coverage_budget_prefix_is_deterministic_and_bounded_on_both_backends() {
    let problem = late_coupled_choice_problem();
    let capacity = NonZeroUsize::new(8).expect("eight");
    for limit in 1..=32 {
        let budget = CpSolveBudget::AssignmentLimit(NonZeroU64::new(limit).expect("positive"));
        let first = solve(
            &ConflictGraphCandidateSelectionBackend,
            &problem,
            budget,
            capacity,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        );
        let repeated = solve(
            &ConflictGraphCandidateSelectionBackend,
            &problem,
            budget,
            capacity,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        );
        let oracle = solve(
            &SmallCandidateSelectionBackend,
            &problem,
            budget,
            capacity,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        );
        let oracle_repeated = solve(
            &SmallCandidateSelectionBackend,
            &problem,
            budget,
            capacity,
            CandidateSelectionPoolPolicy::AssignmentCoverage,
        );
        // Pool timing is intentionally not deterministic; the typed evidence
        // and ranked result are. Limited-prefix arrivals may differ between
        // propagation backends, so agreement is asserted only for the
        // unbounded witness above and for work/status contracts here.
        assert_deterministic(&first, &repeated);
        assert_deterministic(&oracle, &oracle_repeated);
        assert_eq!(
            first.observed_count(),
            repeated.observed_count(),
            "limit {limit}"
        );
        assert_eq!(first.evidence(), repeated.evidence(), "limit {limit}");
        // A propagation backend may prove exhaustion before the assignment
        // limit while the exhaustive oracle still reaches its limit; the
        // shared law is that neither backend exceeds its requested prefix.
        for report in [&first, &oracle] {
            let completed = work(report).completed_assignments;
            assert!(completed <= limit, "limit {limit}: completed {completed}");
            if !matches!(report.status(), CandidateSelectionStatus::Optimal) {
                assert_eq!(completed, limit, "limit {limit}: truncated prefix");
            }
        }
        assert!(first.returned_count() <= 8);
    }
}

// **The generated law: a bounded assignment prefix is deterministic and
// never exceeds its requested work on either backend.**
proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn generated_coverage_budget_prefix_is_deterministic_and_bounded(
        limit in 1_u64..=32_u64
    ) {
        prop_assert!(
            bounded_prefix_holds(&ConflictGraphCandidateSelectionBackend, limit),
            "conflict-graph prefix exceeded its deterministic bound"
        );
        prop_assert!(
            bounded_prefix_holds(&SmallCandidateSelectionBackend, limit),
            "Small backend prefix exceeded its deterministic bound"
        );
    }
}
