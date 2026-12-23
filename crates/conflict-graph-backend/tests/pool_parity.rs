// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![allow(
    clippy::expect_used,
    clippy::wildcard_enum_match_arm,
    reason = "test helpers extract one evidence variant and require successful setup"
)]
#![cfg(not(target_arch = "wasm32"))]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    BackendEvidence, CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolStatus,
    CandidateSelectionProblem, CandidateSelectionSearchTermination, CandidateSelectionSearchWork,
    CandidateSelectionStatus, CandidateSelectionTerminationDisposition, CandidateTupleCost,
    CpSolveBudget, FeatureKey, SmallCandidateSelectionBackend,
    check_candidate_selection_assignment,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;
use proptest::prelude::*;

#[path = "support/mod.rs"]
mod request_support;

fn independent(count: usize) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("independent").with_items((0..count).map(|item| {
        CandidateSelectionItem::new(
            format!("i{item}"),
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        )
    }))
}

fn graph(bits: &[bool], item_count: usize) -> CandidateSelectionProblem {
    let mut problem = independent(item_count);
    let mut bit = 0;
    for left in 0..item_count {
        for right in (left + 1)..item_count {
            for left_candidate in 0_usize..2_usize {
                for right_candidate in 0_usize..2_usize {
                    if bits.get(bit).copied().unwrap_or(false) {
                        problem = problem.with_conflict(CandidateConflict::new(
                            CandidateRef::new(format!("i{left}"), format!("c{left_candidate}")),
                            CandidateRef::new(format!("i{right}"), format!("c{right_candidate}")),
                        ));
                    }
                    bit += 1;
                }
            }
        }
    }
    problem
}

fn fully_permuted(problem: &CandidateSelectionProblem) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new(problem.name.clone())
        .with_items(problem.items.iter().rev().cloned().map(|mut item| {
            item.candidates.reverse();
            item
        }))
        .with_conflicts(
            problem.conflicts.iter().rev().map(|conflict| {
                CandidateConflict::new(conflict.right.clone(), conflict.left.clone())
            }),
        )
}

fn work(
    report: &constraint_solver_model::CandidateSelectionPoolReport,
) -> CandidateSelectionSearchWork {
    report
        .evidence()
        .iter()
        .find_map(|item| match item {
            BackendEvidence::CandidateSelectionSearchWork { work, .. } => Some(*work),
            _ => None,
        })
        .expect("search-work evidence")
}

fn contradiction(
    report: &constraint_solver_model::CandidateSelectionPoolReport,
) -> Option<constraint_solver_model::CandidateSelectionContradiction> {
    report.evidence().iter().find_map(|evidence| {
        let retained = evidence.candidate_selection_retained_contradiction()?;
        match retained {
            constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
                chain: witness,
                ..
            } => Some(witness.as_ref().clone()),
            constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(_) => None,
        }
    })
}

fn check_adjacent_canonical_pools(
    problem: &CandidateSelectionProblem,
    full: NonZeroUsize,
    expected_count: Option<usize>,
) -> Result<(), proptest::test_runner::TestCaseError> {
    let oracle = request_support::solve_pool(
        &SmallCandidateSelectionBackend,
        problem,
        CpSolveBudget::Unbounded,
        full,
    );
    prop_assert_eq!(
        oracle.pool_status(),
        CandidateSelectionPoolStatus::Exhausted
    );
    let n = oracle.solutions().len();
    prop_assert!(n >= 4);
    if let Some(expected) = expected_count {
        prop_assert_eq!(n, expected);
    }
    let mut previous: Option<Vec<_>> = None;
    for capacity in (n - 2)..=n {
        let report = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            problem,
            CpSolveBudget::Unbounded,
            NonZeroUsize::new(capacity).expect("capacity is at least two"),
        );
        prop_assert_eq!(report.solutions(), &oracle.solutions()[..capacity]);
        if let Some(smaller) = previous.as_ref() {
            prop_assert_eq!(smaller.as_slice(), &report.solutions()[..capacity - 1]);
            let appended = &report.solutions()[capacity - 1];
            prop_assert!(
                !report.solutions()[..capacity - 1]
                    .iter()
                    .any(|earlier| earlier.assignment == appended.assignment)
            );
        }
        prop_assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
        let exhausted = capacity == n;
        let pool_status = if exhausted {
            CandidateSelectionPoolStatus::Exhausted
        } else {
            CandidateSelectionPoolStatus::Truncated
        };
        let (observed, stop) =
            if problem.costs.is_empty() && problem.tuple_costs.is_empty() && !exhausted {
                (
                    capacity + 1,
                    CandidateSelectionSearchTermination::GoalSatisfied,
                )
            } else {
                (n, CandidateSelectionSearchTermination::FrontierExhausted)
            };
        prop_assert_eq!(report.pool_status(), pool_status);
        prop_assert_eq!(report.observed_count(), observed);
        prop_assert_eq!(
            Ok(work(&report).completed_assignments),
            u64::try_from(observed)
        );
        prop_assert!(
            report.evidence().iter().any(
                |evidence| matches!(evidence, BackendEvidence::CandidateSelectionSearchTermination {
                disposition: CandidateSelectionTerminationDisposition::Terminated(actual),
                ..
            } if *actual == stop)
            ),
            "wrong termination at capacity {} of {}",
            capacity,
            n
        );
        previous = Some(report.solutions().to_vec());
    }
    Ok(())
}

#[test]
fn complete_pools_match_oracle_pumpkin_and_independent_checker() {
    let problem = independent(2);
    let requested = NonZeroUsize::new(4).expect("four");
    let specialized = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        requested,
    );
    let single = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(
        single.assignment(),
        Some(&specialized.solutions()[0].assignment)
    );
    let oracle = request_support::solve_pool(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        requested,
    );
    let pumpkin = request_support::solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        requested,
    );
    assert_eq!(specialized.status(), oracle.status());
    assert_eq!(specialized.pool_status(), oracle.pool_status());
    assert_eq!(specialized.solutions(), oracle.solutions());
    assert_eq!(contradiction(&specialized), contradiction(&oracle));
    assert_eq!(specialized.status(), pumpkin.status());
    assert_eq!(specialized.pool_status(), pumpkin.pool_status());
    assert_eq!(specialized.solutions(), pumpkin.solutions());
    for solution in specialized.solutions() {
        let checked = check_candidate_selection_assignment(
            &problem,
            &solution.assignment,
            format!("specialized/{}", solution.rank),
        );
        assert!(checked.valid, "checker failures: {:?}", checked.failures);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn generated_graphs_obey_parity_checker_and_all_source_permutations(
        bits in prop::collection::vec(any::<bool>(), 0..12),
        prefix_count in 2_usize..=5,
    ) {
        let item_count = bits.len().checked_rem(3).unwrap_or(0) + 1;
        let problem = graph(&bits, item_count);
        let requested = NonZeroUsize::new(1_usize << item_count).expect("non-zero product");
        let specialized = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            &problem, CpSolveBudget::Unbounded, requested,
        );
        let oracle = request_support::solve_pool(
            &SmallCandidateSelectionBackend,
            &problem, CpSolveBudget::Unbounded, requested,
        );
        let pumpkin = request_support::solve_pool(
            &PumpkinCandidateSelectionBackend,
            &problem, CpSolveBudget::Unbounded, requested,
        );
        prop_assert_eq!(specialized.status(), oracle.status());
        prop_assert_eq!(&specialized.pool_status(), &oracle.pool_status());
        prop_assert_eq!(&specialized.solutions(), &oracle.solutions());
        prop_assert_eq!(specialized.status(), pumpkin.status());
        prop_assert_eq!(&specialized.pool_status(), &pumpkin.pool_status());
        prop_assert_eq!(&specialized.solutions(), &pumpkin.solutions());
        for solution in specialized.solutions() {
            let checked = check_candidate_selection_assignment(
                &problem, &solution.assignment, format!("generated/{}", solution.rank),
            );
            prop_assert!(checked.valid, "checker failures: {:?}", checked.failures);
        }

        let permuted = fully_permuted(&problem);
        let permuted_report = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            &permuted, CpSolveBudget::Unbounded, requested,
        );
        prop_assert_eq!(specialized.status(), permuted_report.status());
        prop_assert_eq!(&specialized.pool_status(), &permuted_report.pool_status());
        prop_assert_eq!(&specialized.solutions(), &permuted_report.solutions());
        prop_assert_eq!(work(&specialized), work(&permuted_report));
        let requested_prefix = NonZeroUsize::new(prefix_count).expect("non-zero prefix");
        let prefix = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            &permuted, CpSolveBudget::Unbounded, requested_prefix,
        );
        let expected = oracle.solutions();
        prop_assert_eq!(prefix.status(), oracle.status());
        prop_assert_eq!(prefix.solutions(), &expected[..expected.len().min(prefix_count)]);
        prop_assert_eq!(prefix.observed_count(), expected.len().min(prefix_count + 1));
        let repeated = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            &problem, CpSolveBudget::Unbounded, requested,
        );
        prop_assert_eq!(contradiction(&specialized), contradiction(&repeated));
    }

    /// Both adjacent pairs exist in every draw. Four independent choices extend
    /// the all-c0 assignment, which the generator never forbids.
    #[test]
    fn adjacent_canonical_capacities_extend_the_oracle_prefix(
        mut conflicts in prop::array::uniform12(any::<bool>()),
        cost in prop::option::of(0_i64..4),
    ) {
        for offset in [0, 4, 8] {
            conflicts[offset] = false;
        }
        let mut problem = graph(&conflicts, 3).with_item(CandidateSelectionItem::new(
            "extra",
            ["c0", "c1", "c2", "c3"]
                .into_iter().map(CandidateSelectionCandidate::new).collect(),
        ));
        if let Some(raw_cost) = cost {
            problem = problem.with_cost(CandidateCost::new(
                CandidateRef::new("extra", "c0"), FeatureKey::from("cost"), raw_cost, 1,
                "generated unary cost",
            ));
        }

        let full = NonZeroUsize::new(32).expect("three binary items and a four-choice item");
        check_adjacent_canonical_pools(&problem, full, None)?;
    }

    #[test]
    fn connected_scored_pools_grow_through_three_four_and_five(
        center in any::<bool>(),
        left in any::<bool>(),
        right in any::<bool>(),
        unary_score in 1_i64..5,
        tuple_score in 1_i64..5,
    ) {
        let choice = |bit| if bit { "c1" } else { "c0" };
        let center_ref = CandidateRef::new("i1", choice(center));
        let left_ref = CandidateRef::new("i0", choice(left));
        let right_ref = CandidateRef::new("i2", choice(right));
        // The unrestricted center value permits four pairs. The other
        // center value permits exactly one pair, and it activates a cost.
        let problem = independent(3)
            .with_conflict(CandidateConflict::new(left_ref, center_ref.clone()))
            .with_conflict(CandidateConflict::new(center_ref.clone(), right_ref))
            .with_cost(CandidateCost::new(
                CandidateRef::new("i0", choice(!left)), FeatureKey::from("unary"),
                unary_score, 1, "connected unary cost",
            ))
            .with_tuple_cost(CandidateTupleCost::builder()
                .candidates([center_ref, CandidateRef::new("i2", choice(!right))])
                .feature("tuple").weight(1).value(tuple_score)
                .description("connected tuple cost")
                .sources([CandidateCostSource::new("pool-parity")]).build());
        check_adjacent_canonical_pools(&problem, NonZeroUsize::new(8).expect("binary cube"), Some(5))?;
    }

    #[test]
    fn shared_conflict_free_assignment_budget_prefix_matches_exhaustive_oracle(
        item_count in 1_usize..4_usize,
        raw_limit in 1_u64..9_u64,
    ) {
        let problem = independent(item_count);
        let product = 1_usize << item_count;
        let requested = NonZeroUsize::new(product).expect("non-zero product");
        let limit = raw_limit.min(u64::try_from(product).expect("tiny product"));
        let budget = CpSolveBudget::assignment_limit(limit);
        let specialized = request_support::solve_pool(
            &ConflictGraphCandidateSelectionBackend,
            &problem, budget, requested,
        );
        let oracle = request_support::solve_pool(
            &SmallCandidateSelectionBackend,
            &problem,
            budget,
            requested,
        );
        prop_assert_eq!(specialized.status(), oracle.status());
        prop_assert_eq!(&specialized.pool_status(), &oracle.pool_status());
        prop_assert_eq!(&specialized.solutions(), &oracle.solutions());
        prop_assert_eq!(specialized.assignments_visited(), oracle.assignments_visited());
        prop_assert_eq!(
            work(&specialized).completed_assignments,
            specialized.assignments_visited().expect("specialized count"),
        );
    }
}
