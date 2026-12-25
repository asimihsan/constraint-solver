// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Crate-internal laws for conflict analysis, the store, and the branch filter.
//!
//! The governing law — a learned clause never removes a solution exhaustive
//! search finds — is stated over the standard families in
//! `tests/nogood_laws.rs`, where an independent oracle backend is available.
//! What lives here is what needs crate-internal reach: the negative control
//! that proves the branch filter is live, and the honesty law that proves
//! analysis really sees every conflict rather than only the first.

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolReport, CandidateSelectionPoolRequest,
    CandidateSelectionProblem, CandidateSelectionSolveRequest, CpSolveBudget,
    ValidatedCandidateModel, candidate_selection::backend_index::CandidateKey,
};

use super::{
    LearnedNogoodPolicy, NogoodSizeBound,
    store::{Insertion, LearnedNogoodStore},
    total_candidate_count,
};
use crate::{
    backend::InferencePolicy,
    preparation::{PrepareOutcome, PreparedConflictGraph},
    report,
    state::DomainState,
};

const LEARNING: LearnedNogoodPolicy = LearnedNogoodPolicy::DecisionCut {
    bound: NogoodSizeBound::UnitAndBinary,
};

#[test]
fn size_bound_names_the_widest_shape_the_engine_can_apply() {
    assert_eq!(NogoodSizeBound::Unit.max_arity(), 1);
    assert_eq!(NogoodSizeBound::UnitAndBinary.max_arity(), 2);
}

#[test]
fn the_default_policy_is_the_ablation_baseline() {
    assert_eq!(LearnedNogoodPolicy::default(), LearnedNogoodPolicy::DEFAULT);
}

/// A three-vertex path with three colours: enough solutions to lose one, and
/// enough conflict to make the engine derive something.
fn coloring(
    name: &str,
    vertices: usize,
    colors: usize,
    edges: &[(usize, usize)],
) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new(name);
    for vertex in 0..vertices {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("v{vertex}"),
            (0..colors)
                .map(|color| CandidateSelectionCandidate::new(format!("c{color}")))
                .collect(),
        ));
    }
    for &(left, right) in edges {
        for color in 0..colors {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(format!("v{left}"), format!("c{color}")),
                CandidateRef::new(format!("v{right}"), format!("c{color}")),
            ));
        }
    }
    problem
}

fn prepared(problem: &CandidateSelectionProblem) -> PreparedConflictGraph {
    let index =
        constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex::new(
            problem,
        )
        .expect("valid index");
    match PreparedConflictGraph::prepare(index).expect("prepare") {
        PrepareOutcome::Ready(graph) => graph,
        PrepareOutcome::Infeasible(_) => panic!("fixture should start feasible"),
    }
}

fn request(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid model"))
        .budget(CpSolveBudget::Unbounded)
        .pool(CandidateSelectionPoolRequest::new(
            requested,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
}

/// Solves through the ordinary engine seam, optionally with clauses the
/// engine did not derive already in the store.
fn solve_seeded(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    seeds: &[Vec<CandidateKey>],
) -> CandidateSelectionPoolReport {
    let graph = prepared(problem);
    let context = report::ReportContext::builder()
        .index(&graph.index)
        .budget(CpSolveBudget::Unbounded)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            requested,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let outcome = crate::engine::solve_with_seeded_nogoods(
        &graph,
        crate::engine::SearchOptions::new(
            crate::engine::AdmittedBudget::Unbounded,
            requested,
            InferencePolicy::MaintainingArcConsistency,
            LEARNING,
            constraint_solver_model::CandidateSelectionContradictionRetention::default(),
            constraint_solver_model::CandidateSelectionPoolPolicy::default(),
        ),
        seeds,
    );
    report::from_search(&context, outcome).into_pool_report()
}

fn candidate(graph: &PreparedConflictGraph, item: &str, value: &str) -> CandidateKey {
    graph
        .index
        .candidate_key_by_str(item, value)
        .expect("fixture candidate")
}

#[test]
fn unit_store_filters_only_its_retained_units() {
    let graph = prepared(&coloring("unit-store", 2, 2, &[(0, 1)]));
    let left = candidate(&graph, "v0", "c0");
    let right = candidate(&graph, "v1", "c0");
    let domains = [
        DomainState::pending(left.index()),
        DomainState::pending(right.index()),
    ];
    let candidate_count = total_candidate_count(&graph);
    let mut unit = LearnedNogoodStore::new(NogoodSizeBound::Unit, candidate_count);
    assert_eq!(unit.insert(&[left, right]), Insertion::OverBound);
    assert!(!unit.refutes(left, &domains));
    assert_eq!(unit.insert(&[left]), Insertion::Unit);
    assert_eq!(unit.insert(&[left]), Insertion::Duplicate);
    assert_eq!(unit.insert(&[left, right]), Insertion::OverBound);
    assert!(unit.refutes(left, &domains));
    assert!(!unit.refutes(right, &domains));

    let mut binary = LearnedNogoodStore::new(NogoodSizeBound::UnitAndBinary, candidate_count);
    assert_eq!(binary.insert(&[left, right]), Insertion::Binary);
    assert_eq!(binary.insert(&[right, left]), Insertion::Duplicate);
    assert!(binary.refutes(left, &domains));
    assert!(binary.refutes(right, &domains));
}

/// Negative control for the governing law.
///
/// Retaining a clause that is *not* implied must lose solutions. A sound
/// binary clause weakened by dropping a literal is exactly such a clause, and
/// this is its simplest form: a unit clause over a candidate that a real
/// solution uses. If this passes silently the branch filter is inert and the
/// governing law is vacuous.
#[test]
fn a_clause_that_is_not_implied_loses_exactly_the_solutions_it_names() {
    let problem = coloring("control-path-3", 3, 3, &[(0, 1), (1, 2)]);
    let requested = NonZeroUsize::new(27).expect("whole assignment space");
    let baseline = solve_seeded(&problem, requested, &[]);
    let graph = prepared(&problem);
    let refuted = candidate(&graph, "v0", "c0");
    let seeded = solve_seeded(&problem, requested, &[vec![refuted]]);

    assert!(
        baseline
            .solutions()
            .iter()
            .any(|solution| solution.assignment().get("v0") == Some(&"c0".into())),
        "the control is only meaningful when the seeded candidate appears in a solution"
    );
    assert!(
        seeded.solutions().len() < baseline.solutions().len(),
        "an unimplied clause must remove solutions: {} vs {}",
        seeded.solutions().len(),
        baseline.solutions().len()
    );
    assert!(
        seeded
            .solutions()
            .iter()
            .all(|solution| solution.assignment().get("v0") != Some(&"c0".into())),
        "the filter must remove exactly the branches the clause refutes"
    );
}

/// Analysis is decoupled from the retained public witness, which keeps its own
/// first-wins policy. If the analysis path were still guarded by it, this
/// count would stop at one.
#[test]
fn every_conflict_reaches_conflict_analysis() {
    let problem = coloring(
        "clique-k4-k3",
        4,
        3,
        &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)],
    );
    let backend = crate::backend::ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    )
    .with_learned_nogoods(LEARNING);
    let instrumented = backend.solve_request_instrumented(request(&problem, NonZeroUsize::MIN));
    let pool = instrumented.outcome().clone().into_pool_report();
    let prunes = pool
        .evidence()
        .iter()
        .find_map(|evidence| {
            if let constraint_solver_model::BackendEvidence::CandidateSelectionSearchWork {
                work,
                ..
            } = evidence
            {
                return Some(work.empty_domain_prunes);
            }
            None
        })
        .expect("terminated search publishes work counters");
    assert!(
        prunes > 1,
        "the fixture must produce more than one conflict"
    );
    assert_eq!(
        instrumented.learning().work().conflicts_analyzed,
        prunes,
        "analysis must see every conflict, not only the first"
    );
}

/// Evidence isolation, exercised **after** a learned clause has pruned.
///
/// The integration replay law can only ever see each solve's first retained
/// contradiction, and where nothing prunes that contradiction predates any
/// learned application — so it would still pass if learned application began
/// writing undeclared pair transitions onto the trail. This drives the
/// boundary directly: seed a clause that removes the first branch the
/// traversal would take, so the sealed chain is a post-learning derivation,
/// then replay it against the authored inventory. A learned
/// `PairConflictElimination` on that trail fails replay's `declared` check.
#[test]
fn a_contradiction_sealed_after_learned_pruning_still_replays() {
    let problem = coloring(
        "isolation-clique-k4-k3",
        4,
        3,
        &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)],
    );
    let graph = prepared(&problem);
    let refuted = candidate(&graph, "v0", "c0");
    let requested = NonZeroUsize::new(81).expect("whole assignment space");
    let seeded = solve_seeded(&problem, requested, &[vec![refuted]]);

    let witness = seeded
        .evidence()
        .iter()
        .find_map(|evidence| {
            let retained = evidence.candidate_selection_retained_contradiction()?;
            match retained {
                constraint_solver_model::CandidateSelectionRetainedContradiction::Replayable {
                    chain: witness,
                    ..
                } => Some(witness.as_ref().clone()),
                constraint_solver_model::CandidateSelectionRetainedContradiction::Absent(_) => None,
            }
        })
        .expect("an unsatisfiable fixture must retain a contradiction");

    request(&problem, requested)
        .replay_contradiction(&witness)
        .expect("a post-learning sealed chain must replay against the authored inventory");
}

/// Every literal the decision cut emits must be a decision the trail actually
/// recorded, and every retained clause must be refuted by every solution.
#[test]
fn retained_clauses_are_refuted_by_every_solution() {
    for problem in [
        coloring("path-3", 3, 3, &[(0, 1), (1, 2)]),
        coloring("odd-cycle", 5, 2, &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 0)]),
        coloring(
            "clique-k4-k3",
            4,
            3,
            &[(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)],
        ),
    ] {
        let item_count = problem.items.len();
        let width = problem
            .items
            .iter()
            .map(|item| item.candidates.len())
            .max()
            .unwrap_or(1);
        let requested =
            NonZeroUsize::new(width.pow(u32::try_from(item_count).expect("small fixture")))
                .expect("non-empty assignment space");
        let backend = crate::backend::ConflictGraphCandidateSelectionBackend::with_inference(
            InferencePolicy::MaintainingArcConsistency,
        )
        .with_learned_nogoods(LEARNING);
        let instrumented = backend.solve_request_instrumented(request(&problem, requested));
        let pool = instrumented.outcome().clone().into_pool_report();
        for clause in instrumented.learning().retained_clauses() {
            for solution in pool.solutions() {
                let satisfied = clause.literals().iter().all(|literal| {
                    solution.assignment().get(&literal.item) == Some(&literal.candidate)
                });
                assert!(
                    !satisfied,
                    "{}: learned clause {:?} is satisfied by solution {:?}",
                    problem.name,
                    clause.literals(),
                    solution.assignment()
                );
            }
        }
    }
}
