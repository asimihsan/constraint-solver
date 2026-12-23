// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reusable nogoods derived from the sealed contradiction chain.
//!
//! A conflict seals an ordered, antecedent-closed chain of logical
//! transitions. This module resolves that chain backwards into the **decision
//! cut** — the set of branching constraints whose conjunction the authored
//! inventory refutes (van Beek, *Handbook of Constraint Programming* ch. 4,
//! Definition 4.7 case 1) — and retains the results the engine can already act
//! on.
//!
//! Two properties of the retained clauses are load-bearing and are not
//! obvious from the code that uses them:
//!
//! - **A retained clause is applied at the branch point, never by
//!   propagation.** Routing a learned removal through the ordinary
//!   propagation path would write a `PairConflictElimination` onto the logical
//!   trail, and public replay refuses any pair that is not a *declared*
//!   conflict, so every proof sealed afterwards would stop replaying.
//!   Filtering candidate trials touches no domain and writes no trail entry,
//!   so a learned fact can never reach public evidence.
//! - **No derivation can use a learned clause as an antecedent**, precisely
//!   because learned clauses never appear on the trail. Soundness is therefore
//!   one induction over authored transitions, with no store invariant to
//!   maintain.
//!
//! The store needs no capacity bound: clauses are deduplicated and their arity
//! is at most two, so the retained set is bounded by the problem's own
//! candidate-pair count rather than by a constant chosen here. That bound is
//! quadratic and unmeasured at scale; see `LearnedNogoodStore`.

#![allow(
    clippy::redundant_pub_crate,
    reason = "learning state is crate-internal but shared with the engine and the report mapper"
)]

#[path = "learning/analysis.rs"]
mod analysis;
#[path = "learning/statistics.rs"]
mod statistics;
#[path = "learning/store.rs"]
mod store;

use serde::{Deserialize, Serialize};

use constraint_solver_model::candidate_selection::backend_index::CandidateKey;

use crate::{
    preparation::PreparedConflictGraph,
    state::{DenseLogicalTransition, DomainState},
};

use analysis::ConflictAnalyzer;
pub(crate) use statistics::DenseLearnedNogoodStatistics;
pub use statistics::{LearnedNogoodClause, LearnedNogoodStatistics, LearnedNogoodWork};
use store::{Insertion, LearnedNogoodStore};

/// Largest learned-clause arity the engine is able to act on.
///
/// This increment installs no clause store and no watched literals, so only
/// the shapes the engine already handles are expressible: a unit clause is a
/// value removal and a binary clause has the shape of a declared
/// `CandidateConflict`. A wider bound is deliberately unconstructible rather
/// than accepted and silently ignored.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NogoodSizeBound {
    /// Retain only clauses over a single candidate.
    Unit,
    /// Retain clauses over one or two candidates.
    #[default]
    UnitAndBinary,
}

impl NogoodSizeBound {
    /// Returns the largest retained arity.
    #[must_use]
    pub const fn max_arity(self) -> usize {
        match self {
            Self::Unit => 1,
            Self::UnitAndBinary => 2,
        }
    }
}

/// Whether the engine derives and reuses nogoods, and which clauses it keeps.
///
/// The `Disabled` arm exists because the ablation it enables is the
/// deliverable of this increment: learning must be shown to change work
/// without changing results, and that comparison needs both sides of one
/// build.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LearnedNogoodPolicy {
    /// Seal contradictions as before and derive nothing.
    Disabled,
    /// Analyse every conflict, take the decision cut, and retain the clauses
    /// whose arity is within `bound`.
    DecisionCut {
        /// Largest retained clause arity.
        bound: NogoodSizeBound,
    },
}

impl LearnedNogoodPolicy {
    /// The policy applied by every constructor that does not name one.
    pub const DEFAULT: Self = Self::Disabled;
}

impl Default for LearnedNogoodPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Solve-local conflict-analysis state.
///
/// `Disabled` holds no scratch at all, so the ablation baseline allocates
/// nothing and pays no per-conflict cost.
#[derive(Debug)]
pub(crate) enum LearningState {
    /// No derivation and no store.
    Disabled,
    /// Derivation scratch, the retained store, and the counters.
    Enabled(Box<LearningWorkspace>),
}

/// Scratch, store and counters for one instrumented traversal.
#[derive(Debug)]
pub(crate) struct LearningWorkspace {
    analyzer: ConflictAnalyzer,
    store: LearnedNogoodStore,
    statistics: DenseLearnedNogoodStatistics,
}

impl LearningState {
    pub(crate) fn new(policy: LearnedNogoodPolicy, graph: &PreparedConflictGraph) -> Self {
        match policy {
            LearnedNogoodPolicy::Disabled => Self::Disabled,
            LearnedNogoodPolicy::DecisionCut { bound } => {
                let candidate_count = total_candidate_count(graph);
                Self::Enabled(Box::new(LearningWorkspace {
                    analyzer: ConflictAnalyzer::new(graph.index.item_count(), candidate_count),
                    store: LearnedNogoodStore::new(bound, candidate_count),
                    statistics: DenseLearnedNogoodStatistics::default(),
                }))
            }
        }
    }

    /// Derives the decision cut for one conflict and retains what it can.
    ///
    /// Called at every conflict, not only the first: the retained *public*
    /// contradiction keeps its own first-wins policy, which this deliberately
    /// does not share.
    pub(crate) fn analyze_conflict(
        &mut self,
        graph: &PreparedConflictGraph,
        trail: &[DenseLogicalTransition],
        contradicted_item: usize,
    ) {
        let Self::Enabled(workspace) = self else {
            return;
        };
        workspace.statistics.observe_conflict();
        let Some(cut) = workspace.analyzer.analyze(graph, trail, contradicted_item) else {
            workspace.statistics.observe_incomplete_analysis();
            return;
        };
        let nogood = cut.literals;
        workspace
            .statistics
            .observe_derivation(nogood, cut.shape.prefix_shaped);
        match workspace.store.insert(nogood) {
            Insertion::Vacuous => workspace.statistics.observe_vacuous(),
            Insertion::Unit => workspace.statistics.observe_retained_unit(nogood),
            Insertion::Binary => workspace.statistics.observe_retained_binary(nogood),
            Insertion::Duplicate => workspace.statistics.observe_duplicate(),
            Insertion::OverBound => workspace.statistics.observe_over_bound(),
        }
    }

    /// Returns whether a retained clause refutes trying `candidate` here.
    pub(crate) fn refutes(&self, candidate: CandidateKey, domains: &[DomainState]) -> bool {
        match self {
            Self::Disabled => false,
            Self::Enabled(workspace) => workspace.store.refutes(candidate, domains),
        }
    }

    /// Charges one skipped candidate trial to the learning counters.
    pub(crate) fn observe_prune(&mut self) {
        if let Self::Enabled(workspace) = self {
            workspace.statistics.observe_prune();
        }
    }

    /// Retains a clause the engine did not derive.
    ///
    /// The negative control for the governing law needs a clause that is
    /// *not* implied — one obtained by dropping a literal from a sound clause
    /// — so that losing a solution proves the branch filter is live. Nothing
    /// in production seeds the store.
    #[cfg(test)]
    pub(crate) fn seed_nogood(&mut self, literals: &[CandidateKey]) {
        if let Self::Enabled(workspace) = self {
            match workspace.store.insert(literals) {
                Insertion::Unit => workspace.statistics.observe_retained_unit(literals),
                Insertion::Binary => workspace.statistics.observe_retained_binary(literals),
                Insertion::Vacuous => workspace.statistics.observe_vacuous(),
                Insertion::Duplicate => workspace.statistics.observe_duplicate(),
                Insertion::OverBound => workspace.statistics.observe_over_bound(),
            }
        }
    }

    /// Removes the accumulated counters for projection into a report.
    pub(crate) fn take_statistics(&mut self) -> DenseLearnedNogoodStatistics {
        match self {
            Self::Disabled => DenseLearnedNogoodStatistics::default(),
            Self::Enabled(workspace) => std::mem::take(&mut workspace.statistics),
        }
    }
}

fn total_candidate_count(graph: &PreparedConflictGraph) -> usize {
    graph
        .index
        .item_keys()
        .map(|item| graph.index.candidate_count_for_item(item))
        .sum()
}

#[cfg(test)]
#[path = "learning_tests.rs"]
mod tests;
