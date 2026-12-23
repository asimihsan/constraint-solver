// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated semantic agreement for bounded assignment diversity.

#![allow(missing_docs, reason = "integration tests have no public API")]
#![expect(clippy::expect_used, reason = "generated capacities are positive")]
#![cfg(not(target_arch = "wasm32"))]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionBackend,
    CandidateSelectionCandidate, CandidateSelectionItem, CandidateSelectionPoolPolicy,
    CandidateSelectionPoolReport, CandidateSelectionProblem, CandidateSelectionSolveRequest,
    CpSolveBudget, FeatureKey, SmallCandidateSelectionBackend, ValidatedCandidateModel,
};
use proptest::prelude::*;

fn fixture(costs: &[bool], conflicts: &[bool], reversed: bool) -> CandidateSelectionProblem {
    let mut items = (0..costs.len()).collect::<Vec<_>>();
    if reversed {
        items.reverse();
    }
    let mut problem = CandidateSelectionProblem::new("generated-binary-pool");
    for item in items {
        let values = if reversed { ["c1", "c0"] } else { ["c0", "c1"] };
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("i{item}"),
            values
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
        if costs[item] {
            problem = problem.with_cost(CandidateCost::new(
                CandidateRef::new(format!("i{item}"), "c1"),
                FeatureKey::from(format!("cost{item}")),
                1,
                1,
                "generated unary cost",
            ));
        }
    }
    for (item, forbidden) in conflicts.iter().copied().enumerate().take(costs.len() - 1) {
        if forbidden {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(format!("i{item}"), "c1"),
                CandidateRef::new(format!("i{}", item + 1), "c1"),
            ));
        }
    }
    problem
}

fn solve(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    capacity: usize,
    policy: CandidateSelectionPoolPolicy,
) -> CandidateSelectionPoolReport {
    backend
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("generated model is valid"))
                .budget(CpSolveBudget::Unbounded)
                .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
                    NonZeroUsize::new(capacity).expect("positive capacity"),
                    policy,
                ))
                .build(),
        )
        .into_pool_report()
}

// Independent truth table: no backend traversal, objective lowering, or pool
// retainer participates in this score-envelope oracle.
fn expected_score_values(costs: &[bool], conflicts: &[bool], capacity: usize) -> Vec<Vec<i64>> {
    let mut scores = (0_usize..(1_usize << costs.len()))
        .filter(|mask| {
            !conflicts
                .iter()
                .copied()
                .enumerate()
                .take(costs.len() - 1)
                .any(|(item, forbidden)| forbidden && (mask >> item) & 3 == 3)
        })
        .map(|mask| {
            let cost = costs
                .iter()
                .enumerate()
                .filter(|(item, charged)| **charged && (mask >> item) & 1 == 1)
                .count();
            vec![
                0,
                i64::try_from(cost).expect("at most five charged choices"),
            ]
        })
        .collect::<Vec<_>>();
    scores.sort();
    scores.truncate(capacity);
    scores
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 96,
        failure_persistence: Some(Box::new(
            proptest::test_runner::FileFailurePersistence::WithSource("proptest-regressions")
        )),
        ..ProptestConfig::default()
    })]

    /// Equivalent declared domains retain equal solutions across supported backends;
    /// diversity preserves the canonical top-K score multiset and canonical elite.
    #[test]
    fn pool_policy_preserves_scores_and_agrees_across_backends_and_declarations(
        costs in prop::collection::vec(any::<bool>(), 2..6),
        conflicts in prop::collection::vec(any::<bool>(), 4),
        capacity in 2_usize..9,
    ) {
        let problem = fixture(&costs, &conflicts, false);
        let reversed = fixture(&costs, &conflicts, true);
        let truth_table_scores = expected_score_values(&costs, &conflicts, capacity);
        let canonical = solve(&SmallCandidateSelectionBackend, &problem, capacity,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder);
        let expected_scores = canonical.solutions().iter().map(|solution| solution.score.clone()).collect::<Vec<_>>();
        for policy in [CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                       CandidateSelectionPoolPolicy::AssignmentCoverage] {
            let oracle = solve(&SmallCandidateSelectionBackend, &problem, capacity, policy);
            let actual = solve(&ConflictGraphCandidateSelectionBackend, &problem, capacity, policy);
            let permuted = solve(&ConflictGraphCandidateSelectionBackend, &reversed, capacity, policy);
            prop_assert_eq!(actual.solutions(), oracle.solutions());
            prop_assert_eq!(actual.solutions(), permuted.solutions());
            prop_assert_eq!(actual.status(), oracle.status());
            prop_assert_eq!(actual.pool_status(), oracle.pool_status());
            let scores = actual.solutions().iter().map(|solution| solution.score.clone()).collect::<Vec<_>>();
            prop_assert_eq!(&scores, &expected_scores);
            let values = scores.iter().map(|score| score.values().to_vec()).collect::<Vec<_>>();
            prop_assert_eq!(&values, &truth_table_scores);
            prop_assert_eq!(actual.solutions().first(), canonical.solutions().first());
        }
    }
}
