// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive raw-leaf parity across recorded study traversals.

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateConflict, CandidateCost, CandidateCostSource, CandidateSelectionBackend as _,
    CandidateSelectionProblem, CandidateSelectionStatus, CandidateTupleCost,
    SmallCandidateSelectionBackend, check_candidate_selection_assignment,
};
use proptest::prelude::*;

use super::super::{BranchingStrategy, BranchingStudyProof, solve};
use super::{at, item, request};

const ARMS: [BranchingStrategy; 5] = [
    BranchingStrategy::Canonical,
    BranchingStrategy::MinimumRemainingValues,
    BranchingStrategy::EffectiveDegree,
    BranchingStrategy::FailureWeightedEffectiveDegree,
    BranchingStrategy::LastConflict,
];

fn generated_model(relations: [u16; 3], unary: [u8; 3], tuple: u8) -> CandidateSelectionProblem {
    let items = ["a", "b", "c"];
    let mut problem = CandidateSelectionProblem::new("generated branching parity").with_items([
        item("a", 3),
        item("b", 3),
        item("c", 2),
    ]);
    for ((left, right, width), relation) in [("a", "b", 3), ("a", "c", 2), ("b", "c", 2)]
        .into_iter()
        .zip(relations)
    {
        for left_ordinal in 0..3 {
            for right_ordinal in 0..width {
                if relation & (1 << (left_ordinal * width + right_ordinal)) != 0 {
                    problem = problem.with_conflict(CandidateConflict::new(
                        at(left, left_ordinal),
                        at(right, right_ordinal),
                    ));
                }
            }
        }
    }
    for (name, value) in items.into_iter().zip(unary) {
        problem = problem.with_cost(CandidateCost::new(
            at(name, 0),
            "unary",
            1,
            i64::from(value),
            "fixture unary cost",
        ));
    }
    problem.with_tuple_cost(
        CandidateTupleCost::builder()
            .candidates([at("a", 1), at("c", 0)])
            .feature("tuple")
            .weight(1)
            .value(i64::from(tuple))
            .description("fixture pair cost")
            .sources([CandidateCostSource::new("branching-law")])
            .build(),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn dynamic_full_proofs_visit_the_exact_raw_multiset_under_source_permutations(
        relations in prop::array::uniform3(0_u16..512),
        unary in prop::array::uniform3(0_u8..5),
        tuple in 0_u8..7,
    ) {
        let problem = generated_model(relations, unary, tuple);
        let mut permuted = problem.clone();
        permuted.items.reverse();
        for item in &mut permuted.items {
            item.candidates.reverse();
        }
        permuted.conflicts.reverse();
        permuted.costs.reverse();
        let oracle = SmallCandidateSelectionBackend.solve_request(request(&problem, NonZeroUsize::MIN.saturating_add(17))).into_pool_report().deterministic_projection();
        prop_assert!(matches!(
            oracle.status, CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Infeasible
        ));
        prop_assert_eq!(oracle.assignments_visited, Some(18));
        let mut expected_leaves = oracle.solutions.iter()
            .map(|solution| &solution.assignment.choices)
            .collect::<Vec<_>>();
        expected_leaves.sort_unstable();
        let proof = oracle.solutions.first().map_or(
            BranchingStudyProof::FrontierInfeasible,
            |best| BranchingStudyProof::FrontierOptimal(Box::new(best.clone())),
        );
        for strategy in ARMS {
            let obtained = solve(request(&problem, NonZeroUsize::MIN), strategy).expect("proved search");
            prop_assert_eq!(&obtained.proof, &proof);
            prop_assert_eq!(
                obtained.traversal_work.completed_assignments,
                u64::try_from(oracle.observed_solutions).expect("small count")
            );
            let mut visited = obtained.trace.leaves.iter()
                .map(|assignment| &assignment.choices)
                .collect::<Vec<_>>();
            visited.sort_unstable();
            prop_assert_eq!(visited.as_slice(), expected_leaves.as_slice());
            if let Some(first) = &obtained.first_feasible {
                let checked = check_candidate_selection_assignment(&problem, &first.assignment, "first-leaf");
                prop_assert!(checked.valid);
                let score = checked.score.expect("independent score");
                prop_assert_eq!(i128::from(score.score.values()[1]), first.cost);
            } else {
                prop_assert!(oracle.solutions.is_empty());
            }
            let permuted_report = solve(request(&permuted, NonZeroUsize::MIN), strategy).expect("permuted search");
            prop_assert_eq!(obtained, permuted_report);
        }
    }
}
