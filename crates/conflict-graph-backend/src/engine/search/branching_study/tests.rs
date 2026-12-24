// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem, ValidatedCandidateModel,
};

use super::*;
use crate::{domain_mask::DomainMask, state::DomainState};

#[path = "tests/leaf_multiset.rs"]
mod leaf_multiset;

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

fn request(
    problem: &CandidateSelectionProblem,
    capacity: NonZeroUsize,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("small checked fixture"))
        .pool(CandidateSelectionPoolRequest::new(
            capacity,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .budget(CpSolveBudget::Unbounded)
        .build()
}
#[test]
fn effective_degree_counts_distinct_live_neighbors_with_conflicts_in_high_words() {
    let mut problem = CandidateSelectionProblem::new("effective-degree-tie");
    let widths: [(&str, usize); 6] = [
        ("a", 3),
        ("b", 2),
        ("fixed", 2),
        ("p", 3),
        ("q", 3),
        ("z", 66),
    ];
    for (name, width) in widths {
        problem = problem.with_item(item(name, width));
    }
    let choice = |name: &str, ordinal: usize| CandidateRef::new(name, format!("v{ordinal:02}"));
    for (left, left_ordinal, right, right_ordinal) in [
        ("a", 0, "fixed", 0),
        ("a", 0, "p", 2),
        ("a", 1, "p", 2),
        ("a", 2, "q", 2),
        ("b", 0, "q", 0),
        ("b", 1, "q", 1),
        ("b", 0, "z", 65),
        ("b", 1, "z", 65),
    ] {
        problem = problem.with_conflict(CandidateConflict::new(
            choice(left, left_ordinal),
            choice(right, right_ordinal),
        ));
    }
    let prepared = PreparedConflictGraph::prepare(
        ValidatedCandidateModel::new(&problem)
            .expect("valid high-word fixture")
            .into_index(),
    )
    .expect("prepare the graph");
    let graph = match prepared {
        PrepareOutcome::Ready(graph) => Some(graph),
        PrepareOutcome::Infeasible(_) => None,
    }
    .expect("all initial domains are alive");
    let order = &graph.item_order;
    let mut domains = graph.domains.clone();
    domains[order[0].index()] = DomainState::open(DomainMask::from_bits(0b11));
    domains[order[2].index()] = DomainState::propagated(1);
    domains[order[3].index()] = DomainState::open(DomainMask::from_bits(0b11));
    domains[order[5].index()] = DomainState::open(DomainMask::from_words(vec![0b11, 0b10]));
    let state = |live_domains| {
        SearchState::new(
            live_domains,
            order.iter().map(|item| item.index()).collect(),
        )
    };
    let live = state(domains.clone());
    let mut mrv = BranchingState::new(BranchingStrategy::MinimumRemainingValues, order.len());
    let mut degree = BranchingState::new(BranchingStrategy::EffectiveDegree, order.len());
    assert_eq!(degree.effective_degree(&graph, &live, order[0]), 0);
    assert_eq!(degree.effective_degree(&graph, &live, order[1]), 2);
    assert_eq!(mrv.select(&graph, &live), Some((0, order[0])));
    assert_eq!(degree.select(&graph, &live), Some((1, order[1])));
    assert_eq!(
        live.domains(),
        domains.as_slice(),
        "selection leaves domains unchanged"
    );

    domains[order[4].index()] = DomainState::propagated(2);
    domains[order[5].index()] = DomainState::open(DomainMask::from_bits(0b111));
    let no_live_conflicts = state(domains);
    assert_eq!(
        degree.effective_degree(&graph, &no_live_conflicts, order[1]),
        0
    );
    assert_eq!(
        degree.select(&graph, &no_live_conflicts),
        Some((0, order[0]))
    );
}

#[test]
fn actual_descent_uses_effective_degree_to_break_an_mrv_tie() {
    let problem = CandidateSelectionProblem::new("three equally wide domains")
        .with_items([item("a", 2), item("b", 2), item("c", 2)])
        .with_conflicts([
            CandidateConflict::new(at("b", 0), at("a", 0)),
            CandidateConflict::new(at("b", 0), at("c", 0)),
        ]);
    for (strategy, expected) in [
        (BranchingStrategy::Canonical, "a"),
        (BranchingStrategy::MinimumRemainingValues, "a"),
        (BranchingStrategy::EffectiveDegree, "b"),
    ] {
        let report = solve(request(&problem, NonZeroUsize::MIN), strategy)
            .expect("the actual traversal proves a solution");
        assert_eq!(
            report.trace.decisions.first().map(AsRef::as_ref),
            Some(expected),
            "check the item the solver really chose"
        );
    }
}

#[test]
fn actual_mrv_recomputes_domain_size_below_the_root() {
    let problem = CandidateSelectionProblem::new("propagation changes the next MRV choice")
        .with_items([item("a", 2), item("b", 4), item("c", 3)])
        .with_conflicts([
            CandidateConflict::new(at("a", 0), at("b", 2)),
            CandidateConflict::new(at("a", 0), at("b", 3)),
        ]);
    let report = solve(
        request(&problem, NonZeroUsize::MIN),
        BranchingStrategy::MinimumRemainingValues,
    )
    .expect("the live-domain study proves a solution");
    let first_two = report
        .trace
        .decisions
        .iter()
        .take(2)
        .map(AsRef::as_ref)
        .collect::<Vec<&str>>();
    assert_eq!(
        first_two,
        ["a", "b"],
        "the propagated b domain has two values, although its authored width is four"
    );
}

fn failed_root_sibling(root_width: usize) -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("one failed root sibling teaches d-e")
        .with_items([
            item("a", root_width),
            item("b", 2),
            item("c", 2),
            item("d", 2),
            item("e", 2),
            item("f", 2),
            item("g", 2),
        ])
        .with_conflicts([
            CandidateConflict::new(at("a", 0), at("d", 1)),
            CandidateConflict::new(at("a", 0), at("f", 1)),
            CandidateConflict::new(at("a", 0), at("g", 1)),
            CandidateConflict::new(at("d", 0), at("e", 0)),
            CandidateConflict::new(at("d", 0), at("e", 1)),
            CandidateConflict::new(at("b", 0), at("c", 0)),
        ])
}

#[test]
fn actual_failed_trial_changes_the_next_live_degree_tie_after_restore() {
    let problem = failed_root_sibling(2);
    let ordinary = solve(
        request(&problem, NonZeroUsize::MIN),
        BranchingStrategy::EffectiveDegree,
    )
    .expect("unweighted proof");
    let weighted = solve(
        request(&problem, NonZeroUsize::MIN),
        BranchingStrategy::FailureWeightedEffectiveDegree,
    )
    .expect("failure-weighted proof");
    let decisions = |trace: &BranchingTrace| {
        trace
            .decisions
            .iter()
            .take(2)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(decisions(&ordinary.trace), ["a", "b"]);
    assert_eq!(decisions(&weighted.trace), ["a", "d"]);
    assert_eq!(ordinary.proof, weighted.proof);
    assert_eq!(
        ordinary.traversal_work.completed_assignments,
        weighted.traversal_work.completed_assignments
    );
    assert_eq!(ordinary.failure_weighting, None);
    assert_eq!(
        weighted.failure_weighting,
        Some(FailureWeightingWork {
            attributed_wipeouts: 2,
            weighted_pairs: 1,
            maximum_weight: 3,
        }),
        "both attributed failures refer to the same unordered pair"
    );
}

#[test]
fn a_root_propagation_wipeout_does_not_raise_a_pair_weight() {
    let problem = failed_root_sibling(1);
    let report = solve(
        request(&problem, NonZeroUsize::MIN),
        BranchingStrategy::FailureWeightedEffectiveDegree,
    )
    .expect("root contradiction is a proved infeasibility");
    assert_eq!(report.proof, BranchingStudyProof::FrontierInfeasible);
    assert_eq!(report.traversal_work.empty_domain_prunes, 1);
    assert_eq!(
        report.failure_weighting,
        Some(FailureWeightingWork {
            attributed_wipeouts: 0,
            weighted_pairs: 0,
            maximum_weight: 1,
        })
    );
}

#[test]
fn last_conflict_prefers_the_failed_item_after_its_domain_reopens() {
    let problem = CandidateSelectionProblem::new("last conflict across sibling branches")
        .with_items([item("a", 2), item("b", 2), item("c", 2), item("d", 2)])
        .with_conflicts([
            CandidateConflict::new(at("a", 0), at("b", 1)),
            CandidateConflict::new(at("c", 0), at("d", 0)),
            CandidateConflict::new(at("c", 0), at("d", 1)),
        ]);
    let canonical = solve(
        request(&problem, NonZeroUsize::MIN),
        BranchingStrategy::Canonical,
    )
    .expect("canonical proof");
    let last_conflict = solve(
        request(&problem, NonZeroUsize::MIN),
        BranchingStrategy::LastConflict,
    )
    .expect("last-conflict proof");
    let first_decisions = |report: &BranchingStudyReport| {
        report
            .trace
            .decisions
            .iter()
            .take(4)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(first_decisions(&canonical), ["a", "c", "d", "b"]);
    assert_eq!(first_decisions(&last_conflict), ["a", "c", "d", "c"]);
    assert_eq!(last_conflict.proof, canonical.proof);
    assert_eq!(last_conflict.traversal_work.completed_assignments, 6);
}
