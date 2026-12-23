// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, DomainStateKind, PrepareOutcome, PreparedConflictGraph,
};
use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
use constraint_solver_model::{
    CandidateConflict, CandidateCost, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionStatus, CpSolveBudget,
    FeatureKey,
};
#[cfg(not(target_arch = "wasm32"))]
use constraint_solver_pumpkin_backend::PumpkinCandidateSelectionBackend;
#[path = "support/mod.rs"]
mod request_support;

fn item(id: &str, candidates: usize) -> CandidateSelectionItem {
    CandidateSelectionItem::new(
        id,
        (0..candidates)
            .map(|n| CandidateSelectionCandidate::new(format!("c{n}")))
            .collect(),
    )
}

fn basic() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("basic")
        .with_item(item("a", 2))
        .with_item(item("b", 2))
}

#[path = "support/backend_tail.rs"]
mod backend_tail;
#[path = "support/high_word.rs"]
mod high_word;
#[path = "support/standard_families.rs"]
mod standard_families;
#[path = "support/structural_replay.rs"]
mod structural_replay;

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn weighted_unary_top_k_has_canonical_ties_across_backends() {
    let problem = basic()
        .with_cost(CandidateCost::new(
            CandidateRef::new("a", "c0"),
            FeatureKey::new("cost"),
            0,
            1,
            "a0",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("a", "c1"),
            FeatureKey::new("cost"),
            1,
            1,
            "a1",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("b", "c0"),
            FeatureKey::new("cost"),
            0,
            1,
            "b0",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("b", "c1"),
            FeatureKey::new("cost"),
            1,
            1,
            "b1",
        ));
    let requested = std::num::NonZeroUsize::new(3).expect("nonzero");
    let graph = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        requested,
    );
    let small = request_support::solve_pool(
        &constraint_solver_model::SmallCandidateSelectionBackend,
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
    assert_eq!(graph.status(), small.status());
    assert_eq!(graph.solutions(), small.solutions());
    assert_eq!(graph.solutions(), pumpkin.solutions());
}

#[test]
fn canonical_solution_is_invariant_to_source_permutation() {
    let make = |reverse: bool| {
        let first = item("a", 2);
        let second = item("b", 2);
        let items = if reverse {
            vec![second, first]
        } else {
            vec![first, second]
        };
        CandidateSelectionProblem::new("permuted").with_items(items)
    };
    let backend = ConflictGraphCandidateSelectionBackend;
    let forward = request_support::solve(&backend, &make(false), CpSolveBudget::Unbounded);
    let reverse = request_support::solve(&backend, &make(true), CpSolveBudget::Unbounded);
    assert_eq!(forward.assignment(), reverse.assignment());
}

#[test]
fn canonical_candidate_order_is_source_order_invariant() {
    let forward = CandidateSelectionProblem::new("candidate-order").with_item(item("a", 2));
    let reverse =
        CandidateSelectionProblem::new("candidate-order").with_item(CandidateSelectionItem::new(
            "a",
            vec![
                CandidateSelectionCandidate::new("c1"),
                CandidateSelectionCandidate::new("c0"),
            ],
        ));
    let first = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &forward,
        CpSolveBudget::Unbounded,
    );
    let second = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &reverse,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(first.assignment(), second.assignment());
}

#[test]
fn empty_problem_has_canonical_empty_assignment() {
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &CandidateSelectionProblem::new("empty"),
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report.assignment().expect("empty assignment").choices.len(),
        0
    );
}

#[test]
fn multiword_widths_are_supported_through_the_graph_backend() {
    let backend = ConflictGraphCandidateSelectionBackend;
    let ok = CandidateSelectionProblem::new("wide").with_item(item("wide", 64));
    let supported_wide = request_support::solve(&backend, &ok, CpSolveBudget::Unbounded);
    assert!(!matches!(
        supported_wide.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    let too_wide = CandidateSelectionProblem::new("too-wide").with_item(item("wide", 65));
    let supported_multiword = request_support::solve(&backend, &too_wide, CpSolveBudget::Unbounded);
    assert!(!matches!(
        supported_multiword.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    let solved = request_support::solve(&backend, &ok, CpSolveBudget::Unbounded);
    assert_eq!(solved.status(), CandidateSelectionStatus::Optimal);
    assert!(
        solved
            .assignment()
            .expect("wide assignment")
            .get("wide")
            .is_some()
    );
    let overwide = request_support::solve(&backend, &too_wide, CpSolveBudget::Unbounded);
    assert_eq!(overwide.status(), CandidateSelectionStatus::Optimal);
    assert!(
        overwide
            .assignment()
            .expect("overwide assignment")
            .get("wide")
            .is_some()
    );
}

#[test]
fn support_report_accepts_nonnegative_unary_costs_and_rejects_negative_costs() {
    let nonnegative = basic().with_cost(CandidateCost::new(
        CandidateRef::new("a", "c0"),
        FeatureKey::new("cost"),
        2,
        1,
        "test",
    ));
    let supported = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &nonnegative,
        CpSolveBudget::Unbounded,
    );
    assert!(!matches!(
        supported.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
    let negative = basic().with_cost(CandidateCost::new(
        CandidateRef::new("a", "c0"),
        FeatureKey::new("cost"),
        -1,
        1,
        "test",
    ));
    let unsupported = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &negative,
        CpSolveBudget::Unbounded,
    );
    assert!(matches!(
        unsupported.status(),
        CandidateSelectionStatus::Unsupported { .. }
    ));
}

#[test]
fn solve_overwide_reason_and_evidence_use_canonical_item_order() {
    let forward = CandidateSelectionProblem::new("overwide")
        .with_item(item("z", 65))
        .with_item(item("a", 66));
    let reverse = CandidateSelectionProblem::new("overwide")
        .with_item(item("a", 66))
        .with_item(item("z", 65));
    let first = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &forward,
        CpSolveBudget::Unbounded,
    );
    let second = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &reverse,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(first.status(), second.status());
    assert_eq!(first.evidence(), second.evidence());
    assert_eq!(first.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(first.assignment(), second.assignment());
}

#[test]
fn ranked_pool_keeps_best_unary_costs_not_dfs_prefix() {
    let problem = CandidateSelectionProblem::new("ranked-unary")
        .with_item(item("a", 3))
        .with_cost(CandidateCost::new(
            CandidateRef::new("a", "c0"),
            "cost-high",
            1,
            10,
            "high",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("a", "c1"),
            "cost-low",
            1,
            1,
            "low",
        ))
        .with_cost(CandidateCost::new(
            CandidateRef::new("a", "c2"),
            "cost-mid",
            1,
            2,
            "mid",
        ));
    let report = request_support::solve_pool(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
        NonZeroUsize::new(2).expect("two"),
    );
    assert_eq!(
        report.pool_status(),
        constraint_solver_model::CandidateSelectionPoolStatus::Truncated
    );
    let choices = report
        .solutions()
        .iter()
        .map(|solution| solution.assignment.get("a").expect("choice").as_str())
        .collect::<Vec<_>>();
    assert_eq!(choices, ["c1", "c2"]);
    assert_eq!(report.observed_count(), 3);
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "test extracts one evidence variant"
)]
fn duplicate_masks_count_only_effective_removals() {
    let problem = basic()
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("b", "c0"),
            CandidateRef::new("a", "c0"),
        ));
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(*work),
            _ => None,
        })
        .expect("work evidence");
    assert_eq!(work.conflict_mask_applications, 1);
    assert_eq!(work.removed_values, 1);
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "test extracts one evidence variant"
)]
fn canonical_work_fixture_has_exhaustive_solution_counters() {
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &basic(),
        CpSolveBudget::Unbounded,
    );
    let work = report
        .evidence()
        .iter()
        .find_map(|evidence| match evidence {
            constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work, ..
            } => Some(*work),
            _ => None,
        })
        .expect("work evidence");
    assert_eq!(work.decisions, 2);
    assert_eq!(work.candidate_trials, 2);
    assert_eq!(work.backtracks, 2);
    assert_eq!(work.completed_assignments, 1);
}

#[test]
fn duplicate_reversed_conflicts_are_symmetric_and_self_conflict_is_unary() {
    let problem = basic()
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("b", "c0"),
            CandidateRef::new("a", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c1"),
            CandidateRef::new("a", "c1"),
        ));
    let index = CandidateSelectionIndex::new(&problem).expect("index");
    let prepared = PreparedConflictGraph::prepare(index).expect("prepare");
    let PrepareOutcome::Ready(graph) = prepared else {
        panic!("self conflict should leave one candidate")
    };
    assert_eq!(graph.domains()[0].kind(), DomainStateKind::SingletonPending);
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
    assert_eq!(
        report
            .assignment()
            .expect("assignment")
            .get("a")
            .map(std::convert::AsRef::as_ref),
        Some("c0")
    );
}

#[test]
fn same_item_distinct_conflicts_are_redundant() {
    let problem = basic().with_conflict(CandidateConflict::new(
        CandidateRef::new("a", "c0"),
        CandidateRef::new("a", "c1"),
    ));
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Optimal);
}

#[test]
fn cross_conflict_can_make_model_infeasible() {
    let problem = basic()
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c1"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c1"),
            CandidateRef::new("b", "c0"),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c1"),
            CandidateRef::new("b", "c1"),
        ));
    let report = request_support::solve(
        &ConflictGraphCandidateSelectionBackend,
        &problem,
        CpSolveBudget::Unbounded,
    );
    assert_eq!(report.status(), CandidateSelectionStatus::Infeasible);
}

#[path = "mac.rs"]
mod mac;
// Maintaining arc consistency proofs live in `mac.rs` to keep this fixture
// module focused and below the repository's source-file size limit.
