// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Non-negative tuple-cost ranking laws for the conflict-graph backend.

#![allow(missing_docs, reason = "integration test module has no public API")]
#![cfg(not(target_arch = "wasm32"))]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, capabilities,
};
use constraint_solver_model::{
    BackendEvidence, CandidateCostSource, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionPoolStatus, CandidateSelectionProblem,
    CandidateSelectionStatus, CandidateTupleCost, CapabilityFeature, CpSolveBudget,
    SmallCandidateSelectionBackend,
};

#[path = "support/mod.rs"]
mod request_support;

type TupleSpec<'spec> = (&'spec [(usize, usize)], i64, i64);

fn problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("tuple-ranking")
        .with_item(CandidateSelectionItem::new(
            "left",
            ["left-0", "left-1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ))
        .with_item(CandidateSelectionItem::new(
            "right",
            ["right-0", "right-1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ))
}

fn tuple(value: i64) -> CandidateTupleCost {
    CandidateTupleCost::builder()
        .candidates([
            CandidateRef::new("left", "left-0"),
            CandidateRef::new("right", "right-0"),
        ])
        .feature("tuple-ranking:active")
        .weight(1)
        .value(value)
        .description("active tuple ranking penalty")
        .sources([CandidateCostSource::new("tuple-ranking-test")])
        .build()
}

fn overlapping_problem(permuted: bool) -> CandidateSelectionProblem {
    let item = |id: &str, candidates: &[&str]| {
        CandidateSelectionItem::new(
            id,
            candidates
                .iter()
                .map(|candidate| CandidateSelectionCandidate::new(*candidate))
                .collect(),
        )
    };
    let items = if permuted {
        vec![
            item("gamma", &["g0", "g1", "g2"]),
            item("alpha", &["a2", "a1", "a0"]),
            item("beta", &["b1", "b0", "b2"]),
        ]
    } else {
        vec![
            item("alpha", &["a0", "a1", "a2"]),
            item("beta", &["b0", "b1", "b2"]),
            item("gamma", &["g0", "g1", "g2"]),
        ]
    };
    CandidateSelectionProblem::new("overlapping-tuples")
        .with_items(items)
        .with_cost(constraint_solver_model::CandidateCost::new(
            CandidateRef::new("alpha", "a1"),
            "unary-alpha",
            2,
            3,
            "alpha unary",
        ))
        .with_cost(constraint_solver_model::CandidateCost::new(
            CandidateRef::new("gamma", "g2"),
            "unary-gamma",
            1,
            4,
            "gamma unary",
        ))
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    CandidateRef::new("alpha", "a0"),
                    CandidateRef::new("beta", "b0"),
                ])
                .feature("tuple-ab")
                .weight(1)
                .value(5)
                .description("alpha beta interaction")
                .sources([CandidateCostSource::new("overlap")])
                .build(),
        )
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    CandidateRef::new("alpha", "a0"),
                    CandidateRef::new("beta", "b0"),
                    CandidateRef::new("gamma", "g0"),
                ])
                .feature("tuple-abg")
                .weight(2)
                .value(3)
                .description("three-way interaction")
                .sources([CandidateCostSource::new("overlap")])
                .build(),
        )
        .with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates([
                    CandidateRef::new("beta", "b0"),
                    CandidateRef::new("gamma", "g0"),
                ])
                .feature("tuple-bg")
                .weight(1)
                .value(2)
                .description("beta gamma interaction")
                .sources([CandidateCostSource::new("overlap")])
                .build(),
        )
}

fn tuple_heavy_problem() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("tuple-heavy");
    for item in 0_usize..5_usize {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("item-{item}"),
            (0_usize..3_usize)
                .map(|candidate| CandidateSelectionCandidate::new(format!("candidate-{candidate}")))
                .collect(),
        ));
    }

    let tuple_specs: &[TupleSpec<'_>] = &[
        (&[(0, 0), (1, 0)][..], 1, 1),
        (&[(0, 1), (1, 1)][..], 1, 2),
        (&[(0, 2), (1, 2)][..], 2, 1),
        (&[(1, 0), (2, 0)][..], 1, 3),
        (&[(1, 1), (2, 1)][..], 2, 2),
        (&[(1, 2), (2, 2)][..], 1, 4),
        (&[(2, 0), (3, 0)][..], 1, 5),
        (&[(2, 1), (3, 1)][..], 2, 3),
        (&[(2, 2), (3, 2)][..], 1, 6),
        (&[(0, 0), (2, 1), (4, 2)][..], 1, 7),
        (&[(0, 1), (3, 2), (4, 0)][..], 2, 2),
        (&[(1, 2), (3, 0), (4, 1)][..], 1, 8),
    ];
    for (tuple_index, &(candidates, weight, value)) in tuple_specs.iter().enumerate() {
        problem = problem.with_tuple_cost(
            CandidateTupleCost::builder()
                .candidates(candidates.iter().map(|(item, candidate)| {
                    CandidateRef::new(format!("item-{item}"), format!("candidate-{candidate}"))
                }))
                .feature(format!("tuple-heavy-{tuple_index}"))
                .weight(weight)
                .value(value)
                .description("tuple-heavy interaction")
                .sources([CandidateCostSource::new("tuple-heavy-test")])
                .build(),
        );
    }
    problem
}

#[test]
fn capability_advertises_non_negative_tuple_costs() {
    assert!(
        capabilities().supports_feature(CapabilityFeature::CandidateTupleCosts),
        "tuple costs are now a supported soft ranking feature"
    );
}

#[test]
fn active_tuple_changes_rank_and_inactive_tuple_is_neutral() {
    let report = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &problem().with_tuple_cost(tuple(10)),
        CpSolveBudget::Unbounded,
        NonZeroUsize::new(4).expect("four"),
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::Exhausted
    );
    let assignments = report
        .solutions()
        .iter()
        .map(|solution| {
            (
                solution.assignment().get("left").expect("left").clone(),
                solution.assignment().get("right").expect("right").clone(),
                solution.score().values()[1],
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        assignments,
        vec![
            ("left-0".into(), "right-1".into(), 0),
            ("left-1".into(), "right-0".into(), 0),
            ("left-1".into(), "right-1".into(), 0),
            ("left-0".into(), "right-0".into(), 10),
        ]
    );
    assert!(report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionSearchWork {
            work,
            ..
        } if work.completed_assignments == 4
    )));
}

#[test]
fn truncated_pool_keeps_best_tuple_ranked_assignments() {
    let report = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &problem().with_tuple_cost(tuple(10)),
        CpSolveBudget::Unbounded,
        NonZeroUsize::new(2).expect("two"),
    );

    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::Truncated
    );
    assert_eq!(report.observed_count(), 4);
    assert_eq!(report.returned_count(), 2);
    assert_eq!(
        report.solutions()[0].assignment().get("right"),
        Some(&"right-1".into())
    );
    assert_eq!(
        report.solutions()[1].assignment().get("left"),
        Some(&"left-1".into())
    );
    assert!(
        report
            .solutions()
            .iter()
            .all(|solution| { solution.score().values()[1] == 0 })
    );
}

#[test]
fn negative_tuple_contribution_remains_typed_unsupported() {
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem().with_tuple_cost(tuple(-1)),
        CpSolveBudget::Unbounded,
    );

    assert!(matches!(
        report.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    let expected = tuple(-1);
    assert!(report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionTerminalCause {
            cause: constraint_solver_model::CandidateSelectionTerminalCause::NegativeTupleContribution {
                cost,
            },
            ..
        } if cost == &expected
    )));
}

#[test]
fn overlapping_tuple_pool_matches_small_oracle_under_permutations() {
    let graph = ConflictGraphCandidateSelectionBackend;
    let requested = NonZeroUsize::new(8).expect("eight");
    let original = overlapping_problem(false);
    let permuted = overlapping_problem(true);
    let graph_original =
        request_support::solve_pool(&graph, &original, CpSolveBudget::Unbounded, requested);
    let graph_permuted =
        request_support::solve_pool(&graph, &permuted, CpSolveBudget::Unbounded, requested);
    let oracle = request_support::solve_pool(
        &SmallCandidateSelectionBackend,
        &original,
        CpSolveBudget::Unbounded,
        requested,
    );
    assert_eq!(graph_original.status(), oracle.status());
    assert_eq!(graph_original.pool_status(), oracle.pool_status());
    assert_eq!(graph_original.solutions(), oracle.solutions());
    assert_eq!(graph_original.solutions(), graph_permuted.solutions());
}

#[test]
fn tuple_heavy_pool_uses_dense_activation_for_every_assignment() {
    let graph = ConflictGraphCandidateSelectionBackend;
    let requested = NonZeroUsize::new(243).expect("three to the fifth");
    let problem = tuple_heavy_problem();
    let graph_report =
        request_support::solve_pool(&graph, &problem, CpSolveBudget::Unbounded, requested);
    let oracle_report = request_support::solve_pool(
        &SmallCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        requested,
    );

    assert_eq!(graph_report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        graph_report.pool_status(),
        CandidateSelectionPoolStatus::Exhausted
    );
    assert_eq!(graph_report.observed_count(), 243);
    assert_eq!(graph_report.solutions(), oracle_report.solutions());
    assert!(graph_report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionSearchWork { work, .. }
            if work.completed_assignments == 243
    )));
}

#[test]
fn tuple_heavy_k_one_measures_visited_work_separately_from_retention() {
    let report = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &tuple_heavy_problem(),
        CpSolveBudget::Unbounded,
        NonZeroUsize::MIN,
    );

    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.pool_status(),
        CandidateSelectionPoolStatus::SingleCandidate
    );
    assert_eq!(report.observed_count(), 243);
    assert_eq!(report.returned_count(), 1);
    assert!(report.evidence().iter().any(|evidence| matches!(
        evidence,
        BackendEvidence::CandidateSelectionSearchWork { work, .. }
            if work.completed_assignments == 243
    )));
}
