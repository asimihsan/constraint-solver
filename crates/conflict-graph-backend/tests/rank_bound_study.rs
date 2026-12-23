// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! A scored rank bound preserves the canonical prefix and honest stop evidence.

#![cfg(all(feature = "search-study", not(target_arch = "wasm32")))]
#![expect(
    clippy::expect_used,
    reason = "study fixtures and their supported requests must validate"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend,
    rank_bound_study::{RankBoundStrategy, RankBoundStudyReport, RankBoundStudyStop, solve},
};
use constraint_solver_model::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateRef,
    CandidateSelectionBackend as _, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest, CandidateSelectionProblem,
    CandidateSelectionSolveRequest, CandidateTupleCost, CpSolveBudget, ExhaustedSearchCycleLimit,
    SmallCandidateSelectionBackend, ValidatedCandidateModel,
};
use proptest::prelude::*;

fn item(id: &str, choices: &[&str]) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        id,
        choices
            .iter()
            .copied()
            .map(CandidateSelectionCandidate::new)
            .collect(),
    )
}

fn unary(item: &str, candidate: &str, score: i64) -> CandidateCost {
    CandidateCost::new(
        CandidateRef::new(item, candidate),
        "unary",
        1,
        score,
        "unary study cost",
    )
}

fn tuple(left: CandidateRef, right: CandidateRef, score: i64) -> CandidateTupleCost {
    CandidateTupleCost::builder()
        .candidates([left, right])
        .feature("tuple")
        .weight(1)
        .value(score)
        .description("tuple study cost")
        .sources([CandidateCostSource::new("rank-bound-test")])
        .build()
}

fn request(
    problem: &CandidateSelectionProblem,
    capacity: NonZeroUsize,
    budget: CpSolveBudget,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid study model"))
        .budget(budget)
        .pool(CandidateSelectionPoolRequest::new(
            capacity,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
}

fn bound(
    problem: &CandidateSelectionProblem,
    capacity: usize,
    budget: CpSolveBudget,
) -> RankBoundStudyReport {
    solve(
        request(
            problem,
            NonZeroUsize::new(capacity).expect("positive capacity"),
            budget,
        ),
        RankBoundStrategy::BranchAndBound,
    )
    .expect("bound study succeeds")
}

fn late_tuple_model() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("bound distinguishes forced and possible tuple costs")
        .with_items([
            item("a", &["a0", "a1"]),
            item("b", &["b0", "b1", "b2"]),
            item("c", &["c0", "c1"]),
        ])
        .with_cost(unary("a", "a0", 5))
        .with_tuple_cost(tuple(
            CandidateRef::new("a", "a1"),
            CandidateRef::new("b", "b0"),
            10,
        ))
}

#[test]
fn a_possible_tuple_cannot_hide_later_improvements_and_a_forced_tuple_can_prune() {
    let model = late_tuple_model();
    let best = bound(&model, 2, CpSolveBudget::Unbounded);
    let oracle = SmallCandidateSelectionBackend
        .solve_request(request(
            &model,
            NonZeroUsize::new(2).expect("positive capacity"),
            CpSolveBudget::Unbounded,
        ))
        .into_pool_report();
    assert_eq!(
        best.solutions,
        oracle.solutions(),
        "charging a merely possible tuple can discard the actual optimum"
    );
    assert_eq!(best.stop, RankBoundStudyStop::RankBoundProved);
    assert_eq!(best.traversal_work.completed_assignments, 6);
    assert_eq!(best.bound_work.pruned_subtrees, 3);
    for solution in best.solutions {
        assert!(
            solution
                .assignment
                .choices
                .iter()
                .any(|(item, choice)| item.as_ref() == "b" && choice.as_ref() == "b1")
        );
    }
}

#[test]
fn scored_pruning_preserves_the_adjacent_prefix_after_a_late_improvement() {
    let model = late_tuple_model();
    let oracle = SmallCandidateSelectionBackend
        .solve_request(request(
            &model,
            NonZeroUsize::new(12).expect("full product"),
            CpSolveBudget::Unbounded,
        ))
        .into_pool_report();
    assert_eq!(oracle.solutions().len(), 12);
    let two = bound(&model, 2, CpSolveBudget::Unbounded);
    let three = bound(&model, 3, CpSolveBudget::Unbounded);
    assert_eq!(two.solutions, three.solutions[..2]);
    assert_eq!(three.solutions, oracle.solutions()[..3]);
    for (capacity, report) in [(2_u64, two), (3, three)] {
        assert_eq!(report.stop, RankBoundStudyStop::RankBoundProved);
        assert!(report.bound_work.pruned_subtrees > 0);
        assert!(report.traversal_work.completed_assignments > capacity);
        assert!(report.traversal_work.completed_assignments < 12);
    }
}

#[test]
fn exact_capacity_and_budget_before_the_omission_witness_do_not_claim_rank_proof() {
    let exactly_two = CandidateSelectionProblem::new("exactly two scored assignments")
        .with_item(item("a", &["a0", "a1"]))
        .with_cost(unary("a", "a0", 0));
    let complete = bound(&exactly_two, 2, CpSolveBudget::Unbounded);
    assert_eq!(complete.stop, RankBoundStudyStop::FrontierExhausted);
    assert_eq!(complete.traversal_work.completed_assignments, 2);
    assert_eq!(complete.bound_work.evaluations, 0);

    let stopped = bound(&late_tuple_model(), 2, CpSolveBudget::assignment_limit(2));
    assert_eq!(
        stopped.stop,
        RankBoundStudyStop::AssignmentBudgetExhausted(NonZeroU64::new(2).expect("limit"))
    );
    assert_eq!(stopped.traversal_work.completed_assignments, 2);
    assert_eq!(stopped.bound_work.evaluations, 0);
}

#[test]
fn an_unresolved_leaf_retains_its_budget_stop_after_an_earlier_rank_prune() {
    let stopped = bound(&late_tuple_model(), 2, CpSolveBudget::assignment_limit(4));
    assert_eq!(
        stopped.stop,
        RankBoundStudyStop::AssignmentBudgetExhausted(NonZeroU64::new(4).expect("limit"))
    );
    assert_eq!(stopped.traversal_work.completed_assignments, 4);
    assert_eq!(stopped.bound_work.pruned_subtrees, 2);
    let cycle_limit = NonZeroU64::new(17).expect("limit");
    let cycle = bound(
        &late_tuple_model(),
        2,
        CpSolveBudget::search_cycle_limit(cycle_limit),
    );
    assert_eq!(
        cycle.stop,
        RankBoundStudyStop::SearchCycleBudgetExhausted(ExhaustedSearchCycleLimit::Total(
            cycle_limit
        ))
    );
    assert_eq!(cycle.bound_work.pruned_subtrees, 1);
    assert_eq!(
        cycle.traversal_work.branching_cycles + cycle.traversal_work.propagation_cycles,
        cycle_limit.get()
    );
}

#[test]
fn one_retained_result_is_enough_to_rank_prune_a_single_result_request() {
    let model = CandidateSelectionProblem::new("one scored retained result")
        .with_items([item("a", &["a0", "a1", "a2"]), item("b", &["b0", "b1"])])
        .with_cost(unary("a", "a1", 5))
        .with_cost(unary("a", "a2", 10));
    let complete = bound(&model, 1, CpSolveBudget::Unbounded);
    assert_eq!(complete.stop, RankBoundStudyStop::RankBoundProved);
    assert_eq!(complete.traversal_work.completed_assignments, 2);
    assert_eq!(complete.bound_work.pruned_subtrees, 2);
}

fn generated_problem(scores: [i64; 6], conflicts: [bool; 6]) -> CandidateSelectionProblem {
    let mut model = CandidateSelectionProblem::new("small scored graph")
        .with_items([
            item("a", &["a0", "a1"]),
            item("b", &["b0", "b1"]),
            item("c", &["c0", "c1"]),
        ])
        .with_tuple_cost(tuple(
            CandidateRef::new("a", "a1"),
            CandidateRef::new("b", "b0"),
            scores[4],
        ))
        .with_tuple_cost(tuple(
            CandidateRef::new("a", "a1"),
            CandidateRef::new("c", "c1"),
            scores[5],
        ));
    for ((item, candidate), score) in [("a", "a0"), ("a", "a1"), ("b", "b0"), ("c", "c1")]
        .into_iter()
        .zip(scores)
    {
        model = model.with_cost(unary(item, candidate, score));
    }
    for ((left, right), forbidden) in [
        (("a", "a0"), ("b", "b0")),
        (("a", "a1"), ("b", "b0")),
        (("a", "a0"), ("c", "c1")),
        (("a", "a1"), ("c", "c1")),
        (("b", "b0"), ("c", "c0")),
        (("b", "b1"), ("c", "c1")),
    ]
    .into_iter()
    .zip(conflicts)
    {
        if forbidden {
            model = model.with_conflict(CandidateConflict::new(
                CandidateRef::new(left.0, left.1),
                CandidateRef::new(right.0, right.1),
            ));
        }
    }
    model
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn scored_study_keeps_adjacent_canonical_ranks(
        scores in prop::array::uniform6(0_i64..5),
        mut conflicts in prop::array::uniform6(any::<bool>()),
    ) {
        // Preserve the all-zero assignment; these two conflicts forbid it.
        conflicts[0] = false;
        conflicts[4] = false;
        let model = generated_problem(scores, conflicts)
            .with_item(item("extra", &["e0", "e1", "e2", "e3"]));
        let full = NonZeroUsize::new(32).expect("full product");
        let oracle = SmallCandidateSelectionBackend
            .solve_request(request(&model, full, CpSolveBudget::Unbounded))
            .into_pool_report();
        let n = oracle.solutions().len();
        prop_assert!(n >= 4);
        let truncated = bound(&model, n - 2, CpSolveBudget::Unbounded);
        let last_omission = bound(&model, n - 1, CpSolveBudget::Unbounded);
        let exhausted = bound(&model, n, CpSolveBudget::Unbounded);

        prop_assert_eq!(exhausted.solutions.as_slice(), oracle.solutions());
        prop_assert_eq!(last_omission.solutions.as_slice(), &exhausted.solutions[..n - 1]);
        prop_assert_eq!(truncated.solutions.as_slice(), &last_omission.solutions[..n - 2]);
        let feasible = u64::try_from(n).expect("bounded product");
        for (capacity, report) in [(n - 2, truncated), (n - 1, last_omission)] {
            let visits = report.traversal_work.completed_assignments;
            prop_assert!(visits > u64::try_from(capacity).expect("bounded capacity"));
            prop_assert!(visits <= feasible);
            let expected_stop = if report.bound_work.pruned_subtrees == 0 {
                prop_assert_eq!(visits, feasible);
                RankBoundStudyStop::FrontierExhausted
            } else {
                RankBoundStudyStop::RankBoundProved
            };
            prop_assert_eq!(report.stop, expected_stop);
        }
        prop_assert_eq!(exhausted.stop, RankBoundStudyStop::FrontierExhausted);
        prop_assert_eq!(exhausted.traversal_work.completed_assignments, feasible);
    }
}

proptest! {
    #[test]
    fn scored_pruning_matches_the_independent_oracle_under_source_permutations(
        scores in prop::array::uniform6(0_i64..5),
        conflicts in prop::array::uniform6(any::<bool>()),
        raw_capacity in 1_usize..=5,
    ) {
        let original = generated_problem(scores, conflicts);
        let mut reversed = original.clone();
        reversed.items.reverse();
        for item in &mut reversed.items { item.candidates.reverse(); }
        reversed.costs.reverse();
        reversed.tuple_costs.reverse();
        reversed.conflicts.reverse();
        let capacity = NonZeroUsize::new(raw_capacity).expect("positive capacity");
        let budget = CpSolveBudget::Unbounded;
        let oracle = SmallCandidateSelectionBackend.solve_request(request(&original, capacity, budget)).into_pool_report();
        let ordinary = ConflictGraphCandidateSelectionBackend.solve_request(request(&original, capacity, budget)).into_pool_report();
        let exhaustive = solve(request(&original, capacity, budget), RankBoundStrategy::Exhaustive).expect("baseline");
        let rank_bound = solve(request(&original, capacity, budget), RankBoundStrategy::BranchAndBound).expect("experiment");
        let permuted = solve(request(&reversed, capacity, budget), RankBoundStrategy::BranchAndBound).expect("permutation");
        prop_assert_eq!(&exhaustive.solutions, ordinary.solutions());
        prop_assert_eq!(&rank_bound.solutions, oracle.solutions());
        prop_assert_eq!(&rank_bound, &permuted);
        prop_assert!(rank_bound.traversal_work.completed_assignments <= exhaustive.traversal_work.completed_assignments);
        if rank_bound.stop == RankBoundStudyStop::RankBoundProved && capacity.get() > 1 {
            prop_assert!(rank_bound.traversal_work.completed_assignments > u64::try_from(capacity.get()).expect("small capacity"));
        }
    }
}
