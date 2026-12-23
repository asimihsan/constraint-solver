// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Explicit-frame traversal and propagation transitions.

#![allow(
    clippy::multiple_inherent_impl,
    reason = "search implementation is split by propagation and traversal ownership"
)]

use std::num::NonZeroUsize;

#[cfg(test)]
use constraint_solver_model::candidate_selection::backend_index::CandidateKey;
use constraint_solver_model::{
    BoundedCandidatePool, CandidateSelectionContradictionRetention, CandidateSelectionPoolPolicy,
    CandidateSelectionSearchWorkCounter, SearchCycleKind,
};

use super::{
    BudgetMeter, BudgetStop, ContradictionRetention as _, Propagation, SearchFailure,
    SearchOutcome, SearchTerminal, cycle_counter,
};
use crate::backend::InferencePolicy;
use crate::learning::LearningState;
use crate::{preparation::PreparedConflictGraph, state::SearchState};

#[cfg(feature = "search-study")]
#[path = "search/branching_study.rs"]
pub mod branching_study;
#[path = "search/propagation.rs"]
mod propagation;
#[cfg(feature = "search-study")]
#[path = "search/rank_bound_study.rs"]
pub mod rank_bound_study;
mod ranking;
#[path = "search/traversal.rs"]
mod traversal;

pub(super) use ranking::RankedSelection;
use ranking::{canonical_candidate_ranks, canonical_item_ranks};
#[cfg(feature = "search-study")]
pub(crate) use traversal::ComponentCursor;
use traversal::DecisionFrame;

#[derive(Clone, Copy)]
enum CanonicalGoal {
    First,
    PrefixWithRemainder(NonZeroUsize),
}

/// Solve-local mutable state that can be moved or paused independently of
/// the immutable prepared graph.
pub(super) struct SearchWorkspace {
    state: SearchState,
    budget: BudgetMeter,
    canonical_goal: Option<CanonicalGoal>,
    #[cfg(feature = "search-study")]
    branching_study: Option<branching_study::BranchingState>,
    #[cfg(feature = "search-study")]
    rank_bound: Option<rank_bound_study::RankBoundState>,
    #[cfg(feature = "search-study")]
    mac_support: Option<crate::mac_support_study::Shadow>,
    solutions: Vec<RankedSelection>,
    observed_solutions: usize,
    ranked: BoundedCandidatePool<RankedSelection>,
    frames: Vec<DecisionFrame>,
    stable_item_rank: Vec<usize>,
    stable_candidate_rank: Vec<usize>,
    retained_contradiction: super::RetainedDenseContradiction,
    retention: CandidateSelectionContradictionRetention,
    /// Every contradiction offered to the retention policy, in order.
    ///
    /// A test seam, and deliberately not library observability: the sequence
    /// exists so a law can name the *exact* first, last and shortest chain
    /// rather than only comparing the policies against each other. Comparing
    /// them against each other lets two swapped implementations pass, which is
    /// what the review found.
    #[cfg(test)]
    offered_contradictions: Vec<crate::state::DenseContradiction>,
    inference: InferencePolicy,
    learning: LearningState,
    /// Reused dense tuple-activation scratch for each visited leaf.
    active_tuple_indices: Vec<usize>,
    /// Reused dense candidate membership generation marks for each visited
    /// leaf. Only selected slots are written; no full bitset clear is needed.
    selected_membership: Vec<u32>,
    /// Reused assignment-choice metadata for pool admission. The expensive
    /// heap-owned selection snapshot is made only after admission.
    selected_choices: Vec<(usize, usize)>,
    membership_generation: u32,
}

pub(super) fn execute(
    graph: &PreparedConflictGraph,
    options: super::SearchOptions,
) -> SearchOutcome {
    run(prepare_workspace(graph, options), graph)
}

#[cfg(feature = "search-study")]
pub(super) fn execute_with_mac_support(
    graph: &PreparedConflictGraph,
    options: super::SearchOptions,
    work: &mut crate::mac_support_study::MacSupportWork,
) -> SearchOutcome {
    let mut workspace = prepare_workspace(graph, options);
    workspace.mac_support = Some(crate::mac_support_study::Shadow::new(graph.arcs.len()));
    let terminal = drive(&mut workspace, graph);
    if let Some(shadow) = workspace.mac_support.take() {
        *work = shadow.finish();
    }
    outcome(workspace, terminal)
}

/// Builds the solve-local workspace without starting propagation.
///
/// Assembly is separate from the run so a test can pre-populate the learned
/// store and observe what an unsound clause does to the solution set. No
/// production caller seeds anything.
fn prepare_workspace(
    graph: &PreparedConflictGraph,
    options: super::SearchOptions,
) -> SearchWorkspace {
    #[cfg(feature = "retention-study")]
    let ranked = BoundedCandidatePool::new_for_study(
        options.requested,
        options.pool_policy,
        options.retention_mechanism,
    );
    #[cfg(not(feature = "retention-study"))]
    let ranked = BoundedCandidatePool::new(options.requested, options.pool_policy);
    // Traversal and rank share the canonical item and candidate order.
    // Assignment coverage may still replace a tied entry later in the search.
    let canonical_goal = if graph.index.costs().is_empty() && graph.index.tuple_costs().is_empty() {
        match (options.requested.get(), options.pool_policy) {
            (1, _) => Some(CanonicalGoal::First),
            (_, CandidateSelectionPoolPolicy::CanonicalAssignmentOrder) => {
                Some(CanonicalGoal::PrefixWithRemainder(options.requested))
            }
            (_, CandidateSelectionPoolPolicy::AssignmentCoverage) => None,
        }
    } else {
        None
    };
    SearchWorkspace {
        state: SearchState::new(
            graph.domains.clone(),
            graph.item_order.iter().map(|item| item.index()).collect(),
        ),
        budget: BudgetMeter::new(options.budget),
        canonical_goal,
        #[cfg(feature = "search-study")]
        branching_study: None,
        #[cfg(feature = "search-study")]
        rank_bound: None,
        #[cfg(feature = "search-study")]
        mac_support: None,
        solutions: Vec::new(),
        observed_solutions: 0,
        ranked,
        frames: Vec::new(),
        stable_item_rank: canonical_item_ranks(&graph.item_order, graph.index.item_count()),
        stable_candidate_rank: canonical_candidate_ranks(&graph.index, &graph.item_order),
        retained_contradiction: super::RetainedDenseContradiction::Absent,
        retention: options.retention,
        #[cfg(test)]
        offered_contradictions: Vec::new(),
        inference: options.inference,
        learning: LearningState::new(options.learning, graph),
        active_tuple_indices: Vec::with_capacity(graph.index.tuple_costs().len()),
        selected_membership: vec![0; graph.index.stats().candidate_count],
        selected_choices: Vec::with_capacity(graph.item_order.len()),
        membership_generation: 0,
    }
}

#[cfg(test)]
pub(super) fn execute_with_seeded_nogoods(
    graph: &PreparedConflictGraph,
    options: super::SearchOptions,
    seeds: &[Vec<CandidateKey>],
) -> SearchOutcome {
    let mut workspace = prepare_workspace(graph, options);
    for seed in seeds {
        workspace.learning.seed_nogood(seed);
    }
    run(workspace, graph)
}

fn run(mut workspace: SearchWorkspace, graph: &PreparedConflictGraph) -> SearchOutcome {
    let terminal = drive(&mut workspace, graph);
    outcome(workspace, terminal)
}

fn drive(workspace: &mut SearchWorkspace, graph: &PreparedConflictGraph) -> SearchTerminal {
    match workspace.propagate(graph, None) {
        Ok(super::Propagation::Feasible) => workspace.run(graph),
        Ok(super::Propagation::Infeasible) => super::SearchTerminal::Exhausted,
        Ok(super::Propagation::Stop(terminal)) => terminal,
        Err(failure) => super::SearchTerminal::Failed(failure),
    }
}

fn outcome(mut workspace: SearchWorkspace, terminal: SearchTerminal) -> SearchOutcome {
    let (ranked, stats) = workspace.ranked.into_sorted();
    workspace.state.work.pool_comparisons = stats.comparisons;
    workspace.state.work.pool_eviction_evaluations = stats.eviction_evaluations;
    workspace.state.work.pool_coverage_replacements = stats.coverage_replacements;
    workspace.state.work.pool_hamming_evaluations = stats.hamming_evaluations;
    workspace.state.work.pool_hamming_coordinates = stats.hamming_coordinates;
    if matches!(terminal, super::SearchTerminal::Failed(_)) {
        workspace.solutions.clear();
    } else {
        workspace.solutions = ranked;
    }
    let learned = workspace.learning.take_statistics();
    SearchOutcome::from_parts(
        terminal,
        workspace.solutions,
        workspace.observed_solutions,
        workspace.state.work,
        workspace.retained_contradiction,
        learned,
    )
}

impl SearchWorkspace {
    /// Hands one conflict to conflict analysis.
    ///
    /// Deliberately unguarded by [`super::RetainedDenseContradiction`]: the
    /// retained *public* witness keeps its first-wins policy, but a learner
    /// that saw only the first conflict of a solve would learn almost
    /// nothing. Learning is charged no search-work counter, because the
    /// analysis walks a trail the search already built and the budget must
    /// keep measuring the same thing on both sides of the ablation.
    fn analyze_conflict(&mut self, graph: &PreparedConflictGraph, contradicted_item: usize) {
        self.learning
            .analyze_conflict(graph, self.state.logical_trail(), contradicted_item);
    }

    /// Offers one derived contradiction to the retention policy.
    ///
    /// The **only** place a contradiction is retained. Both seal sites call
    /// this and neither re-states the rule; the policy is asked before the
    /// chain is sealed, so `FirstObserved` still does no work per conflict once
    /// it holds one.
    fn retain_contradiction(&mut self, contradicted_item: usize) {
        #[cfg(test)]
        if let Some(offered) = self.state.seal_contradiction(contradicted_item) {
            self.offered_contradictions.push(offered);
        }
        if !self.retention.admits(
            &self.retained_contradiction,
            self.state.logical_trail().len(),
        ) {
            return;
        }
        if let Some(chain) = self.state.seal_contradiction(contradicted_item) {
            self.retained_contradiction = super::RetainedDenseContradiction::Replayable {
                retention: self.retention,
                chain,
            };
        }
    }

    fn add_work(
        &mut self,
        counter: CandidateSelectionSearchWorkCounter,
        amount: u64,
    ) -> Result<(), SearchFailure> {
        self.state
            .work
            .checked_add(counter, amount)
            .map_err(SearchFailure::CounterOverflow)
    }

    /// Charges one search cycle of `kind`, or reports the budget that stopped
    /// the run.
    ///
    /// The two kinds are charged to different counters so a budget can bound
    /// one without silently bounding the other. Branching cycles are candidate
    /// trials; propagation cycles are singleton and arc pops. Metering both on
    /// one counter is what made a propagation A/B vary the budget's meaning at
    /// the same time as the policy.
    fn poll_cycle(&mut self, kind: SearchCycleKind) -> Result<Option<BudgetStop>, SearchFailure> {
        if let Some(stop) = self.budget.search_cycle_stop(kind, &self.state.work) {
            return Ok(Some(stop));
        }
        self.add_work(cycle_counter(kind), 1)?;
        Ok(None)
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "search/cost_tests.rs"]
mod cost_tests;

#[cfg(test)]
#[path = "search/retention_oracle_tests.rs"]
mod retention_oracle_tests;
