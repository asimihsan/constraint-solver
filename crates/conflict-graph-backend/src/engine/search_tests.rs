// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_model::candidate_selection::backend_index::CandidateSelectionIndex;
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem,
};
use std::num::NonZeroUsize;

use proptest::prelude::*;

use super::*;
use crate::learning::LearnedNogoodPolicy;
use crate::preparation::{PrepareOutcome, PreparedConflictGraph};
use crate::state::{DomainState, DomainStateKind};

pub(super) fn graph(problem: &CandidateSelectionProblem) -> PreparedConflictGraph {
    let index = CandidateSelectionIndex::new(problem).expect("index");
    match PreparedConflictGraph::prepare(index).expect("prepare") {
        PrepareOutcome::Ready(graph) => graph,
        PrepareOutcome::Infeasible(_) => panic!("test graph should start feasible"),
    }
}

fn problem() -> CandidateSelectionProblem {
    CandidateSelectionProblem::new("engine")
        .with_item(CandidateSelectionItem::new(
            "a",
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ))
        .with_item(CandidateSelectionItem::new(
            "b",
            ["c0", "c1"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ))
        .with_conflict(CandidateConflict::new(
            CandidateRef::new("a", "c0"),
            CandidateRef::new("b", "c0"),
        ))
}

fn search(graph: &PreparedConflictGraph) -> SearchWorkspace {
    search_with_policy(graph, crate::backend::InferencePolicy::SingletonClosure)
}

pub(super) fn search_with_policy(
    graph: &PreparedConflictGraph,
    inference: crate::backend::InferencePolicy,
) -> SearchWorkspace {
    prepare_workspace(
        graph,
        super::super::SearchOptions::new(
            super::super::AdmittedBudget::Unbounded,
            NonZeroUsize::MIN,
            inference,
            LearnedNogoodPolicy::DEFAULT,
            constraint_solver_model::CandidateSelectionContradictionRetention::default(),
            constraint_solver_model::CandidateSelectionPoolPolicy::default(),
        ),
    )
}

/// `support_words_examined` counts **domain words**, not candidate/support
/// pairs.
///
/// The counter's meaning changed with the support test: enumerating the
/// target's set bits one at a time was replaced by a word-wise scan that
/// short-circuits, so there is no per-candidate probe left to count. Words
/// examined is what the scan actually does, and it stays proportional to the
/// cost on wide domains where a per-candidate count no longer could be.
#[test]
fn maintaining_arc_consistency_counts_each_executed_support_probe() {
    let problem = problem().with_conflict(CandidateConflict::new(
        CandidateRef::new("a", "c0"),
        CandidateRef::new("b", "c1"),
    ));
    let graph = graph(&problem);
    let mut search = search_with_policy(
        &graph,
        crate::backend::InferencePolicy::MaintainingArcConsistency,
    );
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
    assert_eq!(
        search.state.work.support_words_examined, 3,
        "one 64-bit domain word is examined per arc revision, and the third \
         arc's source value is already gone when its turn comes"
    );
}

#[test]
fn maintaining_arc_consistency_fixpoint_is_idempotent() {
    let graph = graph(&problem());
    let mut search = search_with_policy(
        &graph,
        crate::backend::InferencePolicy::MaintainingArcConsistency,
    );
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
    let root = search.state.domains().to_vec();
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
    assert_eq!(search.state.domains(), root);
}

#[test]
fn maintaining_arc_consistency_restores_nested_decision_fixpoints() {
    let problem = problem().with_conflict(CandidateConflict::new(
        CandidateRef::new("a", "c1"),
        CandidateRef::new("b", "c1"),
    ));
    let graph = graph(&problem);
    let mut search = search_with_policy(
        &graph,
        crate::backend::InferencePolicy::MaintainingArcConsistency,
    );
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
    let root = search.state.domains().to_vec();
    let mark = search.state.mark().expect("root MAC fixpoint");
    let change = search
        .state
        .replace_domain(0, DomainState::pending(0))
        .expect("decision transition");
    search.state.schedule_singleton(&change);
    assert_eq!(
        search.propagate(&graph, Some(graph.item_order[0])),
        Ok(Propagation::Feasible)
    );
    search.state.restore(mark).expect("nested restoration");
    assert_eq!(search.state.domains(), root);
    assert!(!search.state.has_pending_queue());
}

#[test]
fn maintaining_arc_consistency_kills_duplicate_queue_mutant() {
    let graph = graph(&problem());
    let mut canonical = search_with_policy(
        &graph,
        crate::backend::InferencePolicy::MaintainingArcConsistency,
    );
    assert_eq!(canonical.propagate(&graph, None), Ok(Propagation::Feasible));
    let expected_domains = canonical.state.domains().to_vec();

    let mut reversed = search_with_policy(
        &graph,
        crate::backend::InferencePolicy::MaintainingArcConsistency,
    );
    let mut agenda = super::propagation::ArcAgenda::new(graph.arcs.len());
    for arc in (0..graph.arcs.len()).rev() {
        agenda.enqueue(&mut reversed, arc).expect("valid arc");
        agenda
            .enqueue(&mut reversed, arc)
            .expect("duplicate is harmless");
    }
    assert_eq!(
        reversed.propagate_with_arcs(&graph, &mut agenda),
        Ok(Propagation::Feasible)
    );
    assert_eq!(reversed.state.domains(), expected_domains);
    assert_eq!(
        reversed.state.work.arc_queue_insertions,
        u64::try_from(graph.arcs.len()).expect("arc count fits")
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn maintaining_arc_consistency_closes_under_generated_legal_queue_orders(
        keys in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let graph = graph(&problem());
        let mut canonical = search_with_policy(
            &graph,
            crate::backend::InferencePolicy::MaintainingArcConsistency,
        );
        prop_assert_eq!(canonical.propagate(&graph, None), Ok(Propagation::Feasible));
        let expected_domains = canonical.state.domains().to_vec();

        let mut order = (0..graph.arcs.len()).collect::<Vec<_>>();
        order.sort_by_key(|arc| (keys.get(*arc).copied().unwrap_or_default(), *arc));
        let mut permuted = search_with_policy(
            &graph,
            crate::backend::InferencePolicy::MaintainingArcConsistency,
        );
        let mut agenda = super::propagation::ArcAgenda::new(graph.arcs.len());
        for arc in order {
            agenda.enqueue(&mut permuted, arc).expect("valid arc");
        }
        prop_assert_eq!(
            permuted.propagate_with_arcs(&graph, &mut agenda),
            Ok(Propagation::Feasible)
        );
        prop_assert_eq!(permuted.state.domains(), expected_domains);
    }
}

fn move_workspace(workspace: SearchWorkspace) -> SearchWorkspace {
    workspace
}

#[test]
fn checked_candidate_trial_overflow_fails_closed() {
    let problem = problem();
    let graph = graph(&problem);
    let mut search = search(&graph);
    search.state.work.candidate_trials = u64::MAX;
    assert_eq!(
        search.run(&graph),
        SearchTerminal::Failed(SearchFailure::CounterOverflow(
            constraint_solver_model::CandidateSelectionSearchWorkError {
                counter:
                    constraint_solver_model::CandidateSelectionSearchWorkCounter::CandidateTrials,
                current: u64::MAX,
                increment: 1,
            },
        ))
    );
}

#[test]
fn propagation_is_idempotent_and_terminal_domains_have_no_pending_singletons() {
    let problem = problem();
    let graph = graph(&problem);
    let mut search = search(&graph);
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
    let root = search.state.domains().to_vec();
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
    assert_eq!(search.state.domains(), root);
    let pending_change = search
        .state
        .replace_domain(0, DomainState::pending(0))
        .expect("changed domain");
    search.state.schedule_singleton(&pending_change);
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
    assert!(
        search
            .state
            .domains()
            .iter()
            .all(|domain| domain.kind() != DomainStateKind::SingletonPending)
    );
}

#[test]
fn workspace_can_move_between_fixpoint_pause_and_resume() {
    let problem = problem();
    let graph = graph(&problem);
    let mut paused = search(&graph);
    assert_eq!(paused.propagate(&graph, None), Ok(Propagation::Feasible));
    assert!(
        paused.state.mark().is_ok(),
        "pause must occur at a fixpoint"
    );

    let mut resumed = move_workspace(paused);
    let terminal = resumed.run(&graph);
    assert!(matches!(terminal, SearchTerminal::GoalSatisfied));
    assert_eq!(resumed.observed_solutions, 1);
}

#[test]
fn contradictory_branch_restores_exact_root_before_later_success() {
    let problem = problem().with_conflict(CandidateConflict::new(
        CandidateRef::new("a", "c0"),
        CandidateRef::new("b", "c1"),
    ));
    let graph = graph(&problem);
    let mut search = search(&graph);
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
    let root = search.state.domains().to_vec();
    let mark = search.state.mark().expect("propagation fixpoint");
    let change = search
        .state
        .replace_domain(0, DomainState::pending(0))
        .expect("changed domain");
    search.state.schedule_singleton(&change);
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Infeasible));
    assert!(
        search.state.seal_contradiction(1).is_some(),
        "the contradictory branch should seal before restoration"
    );
    search
        .state
        .restore(mark)
        .expect("valid branch restoration");
    assert_eq!(search.state.domains(), root);
    assert_eq!(
        search.state.seal_contradiction(1),
        None,
        "restoration must remove the previous sibling's logical trail"
    );
    let sibling_change = search
        .state
        .replace_domain(0, DomainState::pending(1))
        .expect("changed domain");
    search.state.schedule_singleton(&sibling_change);
    assert_eq!(search.propagate(&graph, None), Ok(Propagation::Feasible));
}
