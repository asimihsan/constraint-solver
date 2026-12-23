// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical equal-score selection contracts for the Pumpkin backend.

#[path = "support/canonical_ties.rs"]
mod canonical_tie_support;

use std::{
    num::{NonZeroU64, NonZeroUsize},
    time::Duration,
};

use constraint_solver_core::{
    BackendEvidence, CandidateCost, CandidateCostSource, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionCanonicalizationState, CandidateSelectionItem, CandidateSelectionProblem,
    CandidateSelectionStatus, CandidateTupleCost, CpSolveBudget, SmallCandidateSelectionBackend,
    SolveBudgetScope,
};
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;
use proptest::prelude::*;

#[path = "support/candidate_request.rs"]
mod candidate_request;
use candidate_request::{pool_report as solve_pool, report as solve_candidate};

fn candidate(id: &str) -> CandidateSelectionCandidate {
    CandidateSelectionCandidate::new(id)
}

fn tie_problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("canonical-ties")
        .with_item(CandidateSelectionItem::new(
            "item:b",
            vec![
                candidate("candidate:2"),
                candidate("candidate:0"),
                candidate("candidate:1"),
            ],
        ))
        .with_item(CandidateSelectionItem::new(
            "item:a",
            vec![
                candidate("candidate:2"),
                candidate("candidate:0"),
                candidate("candidate:1"),
            ],
        ))
}

#[test]
fn costless_single_solution_matches_exhaustive_canonical_assignment() {
    let problem = tie_problem();
    let expected = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let actual = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(actual.status(), expected.status());
    assert_eq!(actual.score(), expected.score());
    assert_eq!(actual.assignment(), expected.assignment());
}

#[test]
fn tie_heavy_pool_matches_exhaustive_canonical_ranking() {
    let problem = tie_problem();
    let requested = NonZeroUsize::new(5).expect("fixture requests a nonzero pool");
    let expected = solve_pool(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
        requested,
    );
    let actual = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
        requested,
    );

    assert_eq!(actual.status(), expected.status());
    assert_eq!(actual.pool_status(), expected.pool_status());
    assert_eq!(actual.solutions(), expected.solutions());
}

#[test]
fn native_matches_the_pinned_cross_target_canonical_projection() {
    let report = solve_pool(
        &PumpkinCandidateSelectionBackend,
        &canonical_tie_support::problem(),
        CpSolveBudget::unbounded(),
        NonZeroUsize::new(3).expect("fixture requests a nonzero pool"),
    );

    canonical_tie_support::assert_matches_expected_projection(&report);
}

#[test]
fn an_exhausted_pool_budget_is_typed_for_single_and_multi_requests() {
    let problem = tuple_tie_problem();
    let budget = CpSolveBudget::TimeLimit(Duration::ZERO);
    for requested in [1, 3] {
        let report = solve_pool(
            &PumpkinCandidateSelectionBackend,
            &problem,
            budget,
            NonZeroUsize::new(requested).expect("fixture requests a nonzero pool"),
        );

        assert_eq!(report.status(), CandidateSelectionStatus::Unknown);
        assert_eq!(report.returned_count(), 0);
        assert_eq!(
            report
                .evidence()
                .iter()
                .filter(|evidence| matches!(evidence, BackendEvidence::SolveBudget { .. }))
                .count(),
            1,
            "only the caller's declared request budget belongs in public evidence"
        );
        assert!(
            report
                .evidence()
                .contains(&BackendEvidence::SolveBudget { budget })
        );
        assert_eq!(
            report
                .evidence()
                .iter()
                .filter(|evidence| matches!(evidence, BackendEvidence::SolveBudgetScope { .. }))
                .count(),
            1,
            "only one public budget scope belongs in request evidence"
        );
        assert!(
            report
                .evidence()
                .contains(&BackendEvidence::SolveBudgetScope {
                    scope: budget.scope(),
                })
        );
        assert!(
            report
                .evidence()
                .contains(&BackendEvidence::CandidateSelectionCanonicalization {
                    backend: constraint_solver_core::BackendSlot::new(1),
                    state: CandidateSelectionCanonicalizationState::PrimaryIncomplete,
                    completed_levels: 0,
                    total_levels: 2,
                    // The call now issues the primary subsolve against the one
                    // shared termination and it stops immediately, rather than
                    // being skipped by a per-stage budget precheck. Counting the
                    // issued attempt is the honest number.
                    semantic_subsolves: 1,
                    tie_break_subsolves: 0,
                })
        );
    }
}

fn tuple_tie_problem() -> CandidateSelectionProblem {
    let mut problem = tie_problem();
    for item_id in ["item:a", "item:b"] {
        for (candidate_id, value) in [("candidate:0", 0), ("candidate:1", 0), ("candidate:2", 10)] {
            problem = problem.with_cost(CandidateCost::new(
                CandidateRef::new(item_id, candidate_id),
                format!("unary:{item_id}:{candidate_id}"),
                1,
                value,
                "bounded unary tie fixture",
            ));
        }
    }
    problem.with_tuple_cost(
        CandidateTupleCost::builder()
            .candidates([
                CandidateRef::new("item:a", "candidate:0"),
                CandidateRef::new("item:b", "candidate:0"),
            ])
            .feature("tuple:canonical-tie")
            .weight(1)
            .value(1)
            .description("eliminate the lexicographically first unary-tied pair")
            .sources([CandidateCostSource::new("fixture:canonical-ties")])
            .build(),
    )
}

#[test]
fn tuple_cost_tie_globally_skips_an_eliminated_lexicographic_prefix() {
    let problem = tuple_tie_problem();
    let expected = solve_candidate(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    let actual = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );

    assert_eq!(actual.assignment(), expected.assignment());
    let assignment = actual.assignment().expect("canonical optimum");
    assert_eq!(
        assignment.get("item:a").map(ToString::to_string),
        Some("candidate:0".to_owned())
    );
    assert_eq!(
        assignment.get("item:b").map(ToString::to_string),
        Some("candidate:1".to_owned())
    );
}

#[test]
fn complete_and_incomplete_canonicalization_are_typed_and_fail_closed() {
    let problem = tuple_tie_problem();
    let complete = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::unbounded(),
    );
    assert!(
        complete
            .evidence()
            .contains(&BackendEvidence::CandidateSelectionCanonicalization {
                backend: constraint_solver_core::BackendSlot::new(1),
                state: CandidateSelectionCanonicalizationState::Complete,
                completed_levels: 2,
                total_levels: 2,
                semantic_subsolves: 1,
                tie_break_subsolves: 2,
            })
    );

    let incomplete = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::TimeLimit(Duration::ZERO),
    );
    assert_eq!(incomplete.status(), CandidateSelectionStatus::Unknown);
    assert_eq!(incomplete.assignment(), None);
    assert_eq!(incomplete.score(), None);
    assert!(
        incomplete
            .evidence()
            .contains(&BackendEvidence::CandidateSelectionCanonicalization {
                backend: constraint_solver_core::BackendSlot::new(1),
                state: CandidateSelectionCanonicalizationState::PrimaryIncomplete,
                completed_levels: 0,
                total_levels: 2,
                semantic_subsolves: 1,
                tie_break_subsolves: 0,
            })
    );
    assert!(
        incomplete
            .evidence()
            .contains(&BackendEvidence::SolveBudgetScope {
                scope: SolveBudgetScope::WholeRequest,
            })
    );

    let cycle_limited = solve_candidate(
        &PumpkinCandidateSelectionBackend,
        &problem,
        CpSolveBudget::search_cycle_limit(NonZeroU64::MIN),
    );
    assert_ne!(cycle_limited.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(cycle_limited.assignment(), None);
    assert!(
        cycle_limited
            .evidence()
            .contains(&BackendEvidence::SolveBudgetScope {
                scope: SolveBudgetScope::PerSubsolve,
            })
    );
}

fn generated_problem(
    costs: &[Vec<i8>],
    reverse_items: bool,
    candidate_rotations: &[u8],
) -> CandidateSelectionProblem {
    let mut item_indices = (0..costs.len()).collect::<Vec<_>>();
    if reverse_items {
        item_indices.reverse();
    }
    let mut problem = CandidateSelectionProblem::new("generated-canonical-ties");
    let mut rotations = candidate_rotations.iter().copied().cycle();
    for item_index in item_indices {
        let candidate_count = costs[item_index].len();
        let rotation = usize::from(rotations.next().unwrap_or_default())
            .checked_rem(candidate_count)
            .unwrap_or_default();
        let mut candidate_indices = (0..candidate_count).collect::<Vec<_>>();
        candidate_indices.rotate_left(rotation);
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("item:{item_index:02}"),
            candidate_indices
                .into_iter()
                .map(|candidate_index| candidate(&format!("candidate:{candidate_index:02}")))
                .collect(),
        ));
    }
    for (item_index, item_costs) in costs.iter().enumerate() {
        for (candidate_index, cost) in item_costs.iter().copied().enumerate() {
            problem = problem.with_cost(CandidateCost::new(
                CandidateRef::new(
                    format!("item:{item_index:02}"),
                    format!("candidate:{candidate_index:02}"),
                ),
                format!("generated:{item_index:02}:{candidate_index:02}"),
                1,
                i64::from(cost),
                "generated bounded unary cost",
            ));
        }
    }
    problem
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn pumpkin_matches_exhaustive_canonical_prefix_under_input_permutations(
        costs in prop::collection::vec(prop::collection::vec(-3_i8..=3, 1..=4), 1..=4),
        reverse_items in any::<bool>(),
        rotations in prop::collection::vec(any::<u8>(), 1..=4),
    ) {
        let canonical_source = generated_problem(&costs, false, &vec![0; costs.len()]);
        let permuted_source = generated_problem(&costs, reverse_items, &rotations);
        let total_assignments = costs.iter().map(Vec::len).product::<usize>();
        let requested = NonZeroUsize::new(total_assignments.min(8))
            .expect("generated problems contain at least one assignment");

        let expected_single = solve_candidate(
            &SmallCandidateSelectionBackend,
            &canonical_source,
            CpSolveBudget::unbounded(),
        );
        let canonical_single = solve_candidate(
            &PumpkinCandidateSelectionBackend,
            &canonical_source,
            CpSolveBudget::unbounded(),
        );
        let permuted_single = solve_candidate(
            &PumpkinCandidateSelectionBackend,
            &permuted_source,
            CpSolveBudget::unbounded(),
        );
        prop_assert_eq!(canonical_single.status(), expected_single.status());
        prop_assert_eq!(canonical_single.score(), expected_single.score());
        prop_assert_eq!(canonical_single.assignment(), expected_single.assignment());
        prop_assert_eq!(permuted_single.status(), canonical_single.status());
        prop_assert_eq!(permuted_single.score(), canonical_single.score());
        prop_assert_eq!(permuted_single.assignment(), canonical_single.assignment());

        let expected_pool = solve_pool(
            &SmallCandidateSelectionBackend,
            &canonical_source,
            CpSolveBudget::unbounded(),
            requested,
        );
        let canonical_pool = solve_pool(
            &PumpkinCandidateSelectionBackend,
            &canonical_source,
            CpSolveBudget::unbounded(),
            requested,
        );
        let permuted_pool = solve_pool(
            &PumpkinCandidateSelectionBackend,
            &permuted_source,
            CpSolveBudget::unbounded(),
            requested,
        );
        prop_assert_eq!(canonical_pool.status(), expected_pool.status());
        prop_assert_eq!(canonical_pool.pool_status(), expected_pool.pool_status());
        prop_assert_eq!(canonical_pool.solutions(), expected_pool.solutions());
        prop_assert_eq!(permuted_pool.status(), canonical_pool.status());
        prop_assert_eq!(permuted_pool.pool_status(), canonical_pool.pool_status());
        prop_assert_eq!(permuted_pool.solutions(), canonical_pool.solutions());
    }
}
