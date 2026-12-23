// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The conflict vocabulary: what constraint-directed search steers by.
//!
//! One data contract, shared by declared and computed problems alike: **a
//! conflict names the variables in its scope**. A problem that computes
//! conflicts (graph coloring from adjacency, layout constraints from computed
//! geometry) builds a [`ConflictSet`] directly; the declared
//! `⟨scope, test⟩` layer is a convenience that does the same by testing
//! each constraint. There is no separate "conflict source" trait — a
//! conflict-bearing problem is a [`crate::Problem`] whose
//! `Evaluation = ConflictEvaluation<Quality>`, and conflict-directed
//! strategies (min-conflicts repair, conflict-guided destroy) bound on
//! exactly that equation.
//!
//! [`ConflictEvaluation`] is the anti-drift construction: the score's
//! violation count is **derived** from the conflict set at the single
//! constructor, so score and conflicts cannot disagree — the property is
//! unconstructible-wrong, not law-checked. The incidence index (per
//! variable, how many conflicts name it) is likewise derived once at
//! construction; the harness pins it against a recount.
//!
//! Identity discipline: variables are dense `u32` indices behind
//! [`VariableId`], never names — interning happens at the problem's edge,
//! matching the workspace's id conventions.

use std::sync::Arc;

use constraint_solver_model::{FeasibilityFirstScore, ViolationCount};

use crate::search::Evaluation;

/// A dense variable index — the vocabulary conflicts speak in.
///
/// The problem owns the mapping from its domain identities to these
/// indices; the kernel only ever compares and indexes them.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct VariableId(pub u32);

impl VariableId {
    /// This id as a dense slot index, when it addresses one of `bound`
    /// variables — the one conversion every consumer of the dense-id
    /// contract needs, stated once.
    #[must_use]
    pub fn slot_within(self, bound: usize) -> Option<usize> {
        let slot = usize::try_from(self.0).ok()?;
        (slot < bound).then_some(slot)
    }
}

/// One violated constraint: the variables in its scope.
///
/// A scope is a set: it names each variable at most once, matching the
/// constraint-satisfaction convention, and the incidence index counts
/// "how many conflicts name this variable" exactly because of it. Scope
/// order is the problem's to choose and is preserved; it carries no
/// kernel meaning. Weights are deliberately absent — constraint weighting
/// is an evidence-gated future, and its arrival would be a deliberate
/// field addition here, not a reinterpretation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Conflict {
    scope: Box<[VariableId]>,
}

impl Conflict {
    /// A conflict over the given scope.
    ///
    /// # Panics
    ///
    /// Panics on an empty scope (a conflict naming no variables gives
    /// move generation nothing to target) and on a duplicated variable
    /// (a scope is a set; a duplicate would double-count incidence).
    /// Both are contract breaches in the problem, not representable
    /// states.
    #[must_use]
    pub fn new(scope: impl Into<Box<[VariableId]>>) -> Self {
        let named: Box<[VariableId]> = scope.into();
        assert!(
            !named.is_empty(),
            "a conflict must name at least one variable"
        );
        for (position, variable) in named.iter().enumerate() {
            assert!(
                !named[..position].contains(variable),
                "a conflict's scope must name distinct variables"
            );
        }
        Self { scope: named }
    }

    /// The variables this conflict names.
    #[must_use]
    pub const fn scope(&self) -> &[VariableId] {
        &self.scope
    }
}

/// The conflict set of one evaluated state: every violated constraint,
/// plus the derived per-variable incidence index.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConflictSet {
    conflicts: Vec<Conflict>,
    /// `incidence[v]` = how many conflicts name variable `v`. Derived at
    /// construction from the conflicts — one rule, one site.
    incidence: Vec<u32>,
}

impl ConflictSet {
    /// Builds the set and derives the incidence index.
    ///
    /// # Panics
    ///
    /// Panics when a conflict names a variable at or beyond
    /// `variable_count` — an out-of-vocabulary id is a contract breach in
    /// the problem, and indexing on it later would be a lying answer.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "out-of-vocabulary variable ids are a problem-side contract \
                  breach; failing at construction names the site"
    )]
    pub fn new(variable_count: u32, conflicts: Vec<Conflict>) -> Self {
        let mut incidence = vec![0_u32; usize::try_from(variable_count).unwrap_or(usize::MAX)];
        for conflict in &conflicts {
            for variable in conflict.scope() {
                let slot = incidence
                    .get_mut(usize::try_from(variable.0).unwrap_or(usize::MAX))
                    .expect("a conflict must name variables inside the declared count");
                *slot = slot.saturating_add(1);
            }
        }
        Self {
            conflicts,
            incidence,
        }
    }

    /// An empty set over the given vocabulary: the feasible case.
    #[must_use]
    pub fn empty(variable_count: u32) -> Self {
        Self::new(variable_count, Vec::new())
    }

    /// Every violated constraint, in the problem's order.
    #[must_use]
    pub const fn conflicts(&self) -> &[Conflict] {
        self.conflicts.as_slice()
    }

    /// The number of violated constraints — the hard-violation count the
    /// derived score carries.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.conflicts.len()
    }

    /// Whether the state is conflict-free (feasible).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.conflicts.is_empty()
    }

    /// The number of variables in the vocabulary.
    #[must_use]
    pub fn variable_count(&self) -> u32 {
        u32::try_from(self.incidence.len()).unwrap_or(u32::MAX)
    }

    /// How many conflicts name `variable`. Zero for any id outside the
    /// vocabulary — asking about an unknown variable is answerable (it is
    /// in no conflict), unlike *asserting* one in a scope.
    #[must_use]
    pub fn incidence(&self, variable: VariableId) -> u32 {
        usize::try_from(variable.0)
            .ok()
            .and_then(|index| self.incidence.get(index))
            .copied()
            .unwrap_or(0)
    }

    /// The variables named by at least one conflict, in ascending id
    /// order — the deterministic ground set for conflicted-variable
    /// selection.
    pub fn variables_in_conflict(&self) -> impl Iterator<Item = VariableId> + '_ {
        self.incidence
            .iter()
            .enumerate()
            .filter(|(_index, count)| **count > 0)
            .map(|(index, _count)| VariableId(u32::try_from(index).unwrap_or(u32::MAX)))
    }
}

/// One evaluation of a conflict-bearing problem: the conflict set plus
/// the quality, with the score **derived**.
///
/// `violations` is the conflict count by construction, so acceptance and
/// move generation can never disagree about feasibility.
///
/// The conflict set is shared (`Arc`), not owned: the engine clones the
/// evaluation on every best-so-far promotion — which greedy acceptance
/// fires on *every* accepted move — and a conflict set is immutable after
/// construction, so cloning is a reference-count bump rather than a deep
/// copy of the conflict and incidence vectors.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConflictEvaluation<Quality> {
    score: FeasibilityFirstScore<Quality>,
    conflicts: Arc<ConflictSet>,
}

impl<Quality> ConflictEvaluation<Quality> {
    /// Derives the score from the conflict set and pairs them.
    ///
    /// # Panics
    ///
    /// Panics when the conflict count exceeds [`ViolationCount`]'s range —
    /// a set that large is unrepresentable in practice (each conflict is a
    /// heap allocation), and saturating instead would make distinguishable
    /// infeasible states compare equal. Widening the count to `u64` is the
    /// workspace's recorded follow-up if a real consumer ever gets there.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "u32::MAX heap-allocated conflicts is unreachable in \
                  practice; the widening follow-up is recorded"
    )]
    pub fn new(conflicts: ConflictSet, quality: Quality) -> Self {
        let violations = ViolationCount::of(conflicts.conflicts())
            .expect("conflict counts fit the violation counter");
        Self {
            score: FeasibilityFirstScore::new(violations, quality),
            conflicts: Arc::new(conflicts),
        }
    }

    /// The conflict set this evaluation carries.
    #[must_use]
    pub fn conflicts(&self) -> &ConflictSet {
        &self.conflicts
    }
}

impl<Quality: Copy + Ord> Evaluation for ConflictEvaluation<Quality> {
    type Quality = Quality;

    fn score(&self) -> FeasibilityFirstScore<Quality> {
        self.score
    }
}
