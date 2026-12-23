// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Properties of the propagation loop's *cost*: what it allocates, and what it
//! knows without scanning.
//!
//! Separate from `search_tests.rs` because these two ask a different kind of
//! question. Those tests are about what the search computes; these are about
//! what it spends doing so, and they need a heap profiler and a generated space
//! that the correctness tests do not.

use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem,
};

use proptest::prelude::*;

use super::Propagation;
use super::propagation;
use super::tests::{graph, search_with_policy};
use crate::preparation::{PrepareOutcome, PreparedConflictGraph};
use crate::state::DomainState;

/// Two three-valued items where `v0`'s first value conflicts with **every**
/// value of `v1`, so it has no support and an *arc revision* removes it.
///
/// The shape matters. An earlier version of this control pinned `v1` to one
/// colour with self-conflicts, which made `v1` a singleton at preparation — so
/// the singleton cascade did the removal in `apply_neighbor`, the arc revision
/// then found its source value already gone, and the control measured the
/// wrong function's allocation. Here nothing starts as a singleton, the pending
/// queue is empty, and `revise_arc` is the only thing that runs.
fn arc_pruning_problem() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("arc-pruning");
    for vertex in 0..2_usize {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("v{vertex}"),
            ["c0", "c1", "c2"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    for color in ["c0", "c1", "c2"] {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new("v0", "c0"),
            CandidateRef::new("v1", color),
        ));
    }
    problem
}

/// A four-vertex cycle with three colours: every arc is supported at the root,
/// because a value can lose support only when a neighbour's whole domain
/// forbids it and each vertex still has three colours.
///
/// Big enough that the allocation law is measuring something — 24 directed arcs
/// rather than the two a single conflict produces.
fn arc_consistent_problem() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("arc-consistent");
    for vertex in 0..4_usize {
        problem = problem.with_item(CandidateSelectionItem::new(
            format!("v{vertex}"),
            ["c0", "c1", "c2"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    for (left, right) in [(0_usize, 1_usize), (1, 2), (2, 3), (3, 0)] {
        for color in ["c0", "c1", "c2"] {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(format!("v{left}"), color),
                CandidateRef::new(format!("v{right}"), color),
            ));
        }
    }
    problem
}

/// **A supported arc revision allocates nothing, and a pruning one does.**
///
/// Every revision used to heap-allocate three vectors - two `DomainState::mask`
/// calls and a clone - *before* knowing whether the arc pruned anything, and
/// almost every revision is supported and discarded all three. `n-queens-12`
/// performs 35,377 revisions per solve.
///
/// Counting is the only honest statement of this. A wall-clock benchmark says
/// the path got faster; it does not say the allocation is gone, and the next
/// change that reintroduces one reads as noise.
///
/// Both halves live in **one** test on purpose. `dhat` permits one active
/// profiler per process and its block count is process-global, so two tests
/// would either collide or measure each other. For the same reason the law
/// needs one test per process, which Cargo Nextest provides. A thread-parallel
/// harness counts allocations from unrelated tests. The precondition reports
/// any such interference before measuring the revision.
///
/// Native only: `dhat` is a native global-allocator shim.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_supported_arc_revision_allocates_nothing_and_a_pruning_one_allocates() {
    let profiler = dhat::Profiler::builder().testing().build();

    // Precondition: an idle region must show no allocation. If it does, some
    // other thread is allocating into the same process-global counter and no
    // assertion below can mean anything.
    let idle_before = dhat::HeapStats::get().total_blocks;
    std::hint::black_box(0_u64);
    let idle_after = dhat::HeapStats::get().total_blocks;
    assert_eq!(
        idle_after, idle_before,
        "this law needs one test per process (nextest gives that); the \
         process-global allocation counter moved while nothing was running"
    );

    let supported = arc_consistent_problem();
    let supported_graph = graph(&supported);
    let mut search = search_with_policy(
        &supported_graph,
        crate::backend::InferencePolicy::MaintainingArcConsistency,
    );
    let mut arcs = propagation::ArcAgenda::new(supported_graph.arcs.len());
    for arc in 0..supported_graph.arcs.len() {
        arcs.enqueue(&mut search, arc).expect("enqueue");
    }
    assert!(
        supported_graph.arcs.len() >= 16,
        "the fixture must have enough arcs for the count to mean something, \
         not {}",
        supported_graph.arcs.len()
    );

    // The agenda is built before the snapshot on purpose: enqueuing every arc
    // allocates a queue, and that is setup rather than revision work.
    let before = dhat::HeapStats::get().total_blocks;
    let outcome = search.propagate_with_arcs(&supported_graph, &mut arcs);
    let after = dhat::HeapStats::get().total_blocks;

    assert_eq!(outcome, Ok(Propagation::Feasible));
    assert_eq!(
        search.state.work.arc_revisions,
        u64::try_from(supported_graph.arcs.len()).expect("arc count fits"),
        "every enqueued arc must have been revised"
    );
    assert_eq!(
        search.state.work.removed_values, 0,
        "the fixture must be arc-consistent already, or this is not the supported path"
    );
    assert_eq!(
        after - before,
        0,
        "a supported arc revision must not allocate ({} allocations over {} revisions)",
        after - before,
        supported_graph.arcs.len()
    );

    // Control: an *unsupported* arc revision builds a mask, so it must
    // allocate. Without this the law above would pass on code that stopped
    // revising arcs at all. The assertions below pin which value went and by
    // whose hand: `removed_values == 1` and `singleton_propagations == 0`
    // together say the removal was the arc revision's, not the cascade's.
    let pruning = arc_pruning_problem();
    let pruning_graph = graph(&pruning);
    let mut pruning_search = search_with_policy(
        &pruning_graph,
        crate::backend::InferencePolicy::MaintainingArcConsistency,
    );
    let mut pruning_arcs = propagation::ArcAgenda::new(pruning_graph.arcs.len());
    for arc in 0..pruning_graph.arcs.len() {
        pruning_arcs
            .enqueue(&mut pruning_search, arc)
            .expect("enqueue");
    }
    let pruning_before = dhat::HeapStats::get().total_blocks;
    let _outcome = pruning_search.propagate_with_arcs(&pruning_graph, &mut pruning_arcs);
    let pruning_after = dhat::HeapStats::get().total_blocks;
    assert_eq!(
        pruning_search.state.work.singleton_propagations, 0,
        "no singleton may propagate here, or the removal is the cascade's and \
         the control measures the wrong function"
    );
    assert_eq!(
        pruning_search.state.work.removed_values, 1,
        "exactly one value loses its support"
    );
    assert!(
        !pruning_search.state.domain(0).contains(0),
        "the unsupported value must be the one removed"
    );
    assert!(
        pruning_search.state.work.arc_revisions > 0,
        "an arc must have been revised"
    );
    assert!(
        pruning_after > pruning_before,
        "an unsupported arc revision builds a mask, so it must allocate; if it \
         does not, the assertion above is passing for the wrong reason"
    );

    drop(profiler);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// **The maintained empty-domain count answers what a full scan would.**
    ///
    /// The scan it replaced ran after every arc revision - 35,377 times per
    /// `n-queens-12` solve - so it had to go; but a count with two writers is
    /// a fact that can drift, and drift in one direction reports a feasible
    /// state as infeasible while drift in the other misses a contradiction.
    ///
    /// Checked at three points, because the two writers are reached at
    /// different ones: after root propagation, after a decision is propagated,
    /// and after that decision is restored. Restoration is the writer that is
    /// easiest to get wrong, because it puts a domain *back*.
    ///
    /// Written as an equality with the scan rather than as "no domain is
    /// empty": the equality fails under a query that always answers the same
    /// way, which a one-sided assertion would not.
    #[test]
    fn the_empty_domain_count_answers_what_a_full_scan_would(
        bits in prop::collection::vec(any::<bool>(), 0..17),
        inference in prop::sample::select(vec![
            crate::backend::InferencePolicy::SingletonClosure,
            crate::backend::InferencePolicy::MaintainingArcConsistency,
        ]),
    ) {
        let mut problem = CandidateSelectionProblem::new("empty-count")
            .with_items((0..3_usize).map(|item| {
                CandidateSelectionItem::new(
                    format!("i{item}"),
                    ["c0", "c1"]
                        .into_iter()
                        .map(CandidateSelectionCandidate::new)
                        .collect(),
                )
            }));
        let mut bit = 0;
        for left in 0..3_usize {
            for right in (left + 1)..3_usize {
                for left_candidate in 0_usize..2_usize {
                    for right_candidate in 0_usize..2_usize {
                        if bits.get(bit).copied().unwrap_or(false) {
                            problem = problem.with_conflict(CandidateConflict::new(
                                CandidateRef::new(
                                    format!("i{left}"),
                                    format!("c{left_candidate}"),
                                ),
                                CandidateRef::new(
                                    format!("i{right}"),
                                    format!("c{right_candidate}"),
                                ),
                            ));
                        }
                        bit += 1;
                    }
                }
            }
        }
        let index = CandidateSelectionIndex::new(&problem).expect("index");
        let (PrepareOutcome::Ready(graph) | PrepareOutcome::Infeasible(graph)) =
            PreparedConflictGraph::prepare(index).expect("prepare");
        let mut search = search_with_policy(&graph, inference);

        let _root = search.propagate(&graph, None);
        prop_assert_eq!(
            search.state.has_empty_domain(),
            search.state.domains().iter().any(DomainState::is_empty),
            "after root propagation"
        );
        if search.state.has_empty_domain() {
            return Ok(());
        }

        let Ok(mark) = search.state.mark() else {
            return Ok(());
        };
        let Some(change) = search.state.replace_domain(0, DomainState::pending(0)) else {
            return Ok(());
        };
        search.state.schedule_singleton(&change);
        let _branch = search.propagate(&graph, None);
        prop_assert_eq!(
            search.state.has_empty_domain(),
            search.state.domains().iter().any(DomainState::is_empty),
            "after a decision is propagated"
        );

        search.state.restore(mark).expect("valid restoration");
        prop_assert_eq!(
            search.state.has_empty_domain(),
            search.state.domains().iter().any(DomainState::is_empty),
            "after the decision is restored"
        );
    }
}
