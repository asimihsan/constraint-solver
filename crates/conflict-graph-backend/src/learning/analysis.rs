// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Backward resolution of a sealed contradiction chain into a decision cut.
//!
//! The logical trail is truncated on every restoration, so at a conflict it is
//! exactly the root-to-here derivation and every transition's premises appear
//! earlier in the same slice. Analysis is therefore one backward pass over a
//! `Vec` that already exists; no second trail and no decision-level counter is
//! required.
//!
//! Each transition contributes the premises the public replay validator
//! already enforces:
//!
//! | Transition | Literal resolved away | Premises introduced |
//! | --- | --- | --- |
//! | terminal wipeout of `x` | — | `x ≠ a` for every `a` in the initial domain of `x` |
//! | `Decision { selected }` | `item = selected` | none — a branching constraint is a root of the graph |
//! | `ExactOneElimination { selected, removed }` | `item ≠ removed` | `item = selected` |
//! | `PairConflictElimination { selected, removed }` | `item ≠ removed` | `item = selected` (the declared conflict is static, not a premise) |
//! | `NoSupportElimination { removed, support_item }` | `item ≠ removed` | `support_item ≠ s` for every initial `s` that does not conflict with `removed` |
//!
//! The `NoSupportElimination` row is the one that needs an argument, because
//! the transition names no culprit candidate. `revise_arc` removes `removed`
//! because every *live* value of `support_item` lies inside the arc's
//! forbidden mask, and that mask is exactly the union of `removed`'s declared
//! conflict partners on that item (`preparation::prepare_parts` builds it from
//! `index.conflicts()` and `fold_neighbor_masks` folds it by `OR`). So assume
//! every initial value of `support_item` outside the mask has been removed:
//! exact-one forces `support_item` to take some initial value, the assumed
//! premises exclude every value outside the mask, and the *authored* pair
//! conflicts exclude every value inside it. The removal follows, so the
//! premises together with `item = removed` are a nogood. Treating the
//! transition as premise-free instead would claim the removal was
//! unconditional, which is unsound; resolving the premises back to decisions
//! is sound and is what the decision cut does, at the cost of the saturation
//! the arity histogram measures.
//!
//! A `selected` premise may name an implied singleton rather than a decision —
//! `is_active` accepts "the domain is a singleton" and `propagate_singletons`
//! really does fire on implied singletons. Asserting that every `selected` is
//! a decision would claim a decision that was never made, so an implied
//! singleton is expanded into the removals of its siblings, which exact-one
//! entails and which are recorded earlier in the same trail.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    reason = "the derived cut is a plain result value read only by the learning module"
)]

use constraint_solver_model::candidate_selection::backend_index::{CandidateKey, ItemKey};

use crate::{
    domain_mask::DomainMask, preparation::PreparedConflictGraph, state::DenseLogicalTransition,
};

/// Whether a value removal still needs an explanation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RemovalState {
    /// Not part of this derivation.
    Untouched,
    /// Part of this derivation and not yet explained.
    Needed,
    /// Explained by an earlier transition.
    Resolved,
}

/// One derived decision cut, with the property that decides whether it can
/// ever be reused.
///
/// A cut fires again only at a node where all but its deepest literal still
/// hold and the deepest literal is offered once more. Depth-first traversal
/// over a **static** order enumerates each assignment of the decision levels
/// above a given level exactly once, so a cut whose literals occupy exactly
/// the first `k` decision levels — a *prefix-shaped* cut — is dead the moment
/// it is derived: the combination it refutes will never recur. Only a cut with
/// a gap, one that skips a decision level shallower than its deepest literal,
/// can fire again, because the skipped level can advance while the rest of the
/// cut stands.
///
/// The distinction is independent of how a clause is applied — a store with
/// watched literals faces the same recurrence question — so this flag, not the
/// arity histogram alone, is what says whether retaining clauses can pay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct CutShape {
    /// Whether the cut occupies exactly the first `k` decision levels.
    pub(super) prefix_shaped: bool,
}

/// A derived decision cut and its reuse shape.
pub(super) struct DecisionCut<'analysis> {
    pub(super) literals: &'analysis [CandidateKey],
    pub(super) shape: CutShape,
}

/// Reusable scratch for backward conflict resolution.
///
/// Every slot array is indexed by a dense ordinal that already exists
/// (`CandidateKey::global_index`, `ItemKey::index`), and is cleared through a
/// touched list rather than by rescanning, so analysis costs the size of the
/// derivation rather than the size of the problem.
#[derive(Debug)]
pub(super) struct ConflictAnalyzer {
    removal: Vec<RemovalState>,
    positive_expanded: Vec<bool>,
    touched_candidates: Vec<usize>,
    decided_of_item: Vec<Option<CandidateKey>>,
    decision_level_of_item: Vec<usize>,
    touched_items: Vec<usize>,
    nogood: Vec<CandidateKey>,
    outstanding: usize,
}

impl ConflictAnalyzer {
    pub(super) fn new(item_count: usize, candidate_count: usize) -> Self {
        Self {
            removal: vec![RemovalState::Untouched; candidate_count],
            positive_expanded: vec![false; candidate_count],
            touched_candidates: Vec::new(),
            decided_of_item: vec![None; item_count],
            decision_level_of_item: vec![0; item_count],
            touched_items: Vec::new(),
            nogood: Vec::new(),
            outstanding: 0,
        }
    }

    /// Resolves one conflict into the decision cut.
    ///
    /// Returns `None` when the derivation is not antecedent-closed — a premise
    /// whose removal has no earlier transition. Emitting a clause anyway would
    /// assert a refutation that the chain does not justify, so the honest
    /// answer is to learn nothing and count it.
    pub(super) fn analyze(
        &mut self,
        graph: &PreparedConflictGraph,
        trail: &[DenseLogicalTransition],
        contradicted_item: usize,
    ) -> Option<DecisionCut<'_>> {
        self.reset();
        let mut level = 0_usize;
        for transition in trail {
            if let DenseLogicalTransition::Decision { selected } = *transition {
                self.record_decision(selected, level);
                level += 1;
            }
        }
        let wiped = graph.index.item_key_at(contradicted_item)?;
        for ordinal in initial_domain(graph, wiped).set_bits() {
            self.need(graph.index.candidate_key_at(wiped, ordinal)?);
        }
        for transition in trail.iter().rev() {
            if self.outstanding == 0 {
                break;
            }
            match *transition {
                DenseLogicalTransition::Decision { .. } => {}
                DenseLogicalTransition::ExactOneElimination { selected, removed }
                | DenseLogicalTransition::PairConflictElimination { selected, removed } => {
                    if self.resolve(removed) {
                        self.require_positive(graph, selected)?;
                    }
                }
                DenseLogicalTransition::NoSupportElimination {
                    removed,
                    support_item,
                } => {
                    if self.resolve(removed) {
                        self.require_supports(graph, removed, support_item)?;
                    }
                }
            }
        }
        if self.outstanding > 0 {
            return None;
        }
        self.nogood
            .sort_unstable_by_key(|literal| literal.global_index());
        self.nogood.dedup();
        let deepest = self
            .nogood
            .iter()
            .map(|literal| self.decision_level_of_item[literal.item().index()])
            .max();
        let prefix_shaped =
            deepest.is_none_or(|deepest_level| self.nogood.len() == deepest_level + 1);
        Some(DecisionCut {
            literals: &self.nogood,
            shape: CutShape { prefix_shaped },
        })
    }

    fn reset(&mut self) {
        while let Some(slot) = self.touched_candidates.pop() {
            self.removal[slot] = RemovalState::Untouched;
            self.positive_expanded[slot] = false;
        }
        while let Some(item) = self.touched_items.pop() {
            self.decided_of_item[item] = None;
            self.decision_level_of_item[item] = 0;
        }
        self.nogood.clear();
        self.outstanding = 0;
    }

    fn record_decision(&mut self, selected: CandidateKey, level: usize) {
        let item = selected.item().index();
        if self.decided_of_item[item].is_none() {
            self.touched_items.push(item);
        }
        self.decided_of_item[item] = Some(selected);
        self.decision_level_of_item[item] = level;
    }

    fn need(&mut self, removed: CandidateKey) {
        let slot = removed.global_index();
        if self.removal[slot] == RemovalState::Untouched {
            self.removal[slot] = RemovalState::Needed;
            self.touched_candidates.push(slot);
            self.outstanding += 1;
        }
    }

    fn resolve(&mut self, removed: CandidateKey) -> bool {
        let slot = removed.global_index();
        if self.removal[slot] == RemovalState::Needed {
            self.removal[slot] = RemovalState::Resolved;
            self.outstanding -= 1;
            return true;
        }
        false
    }

    /// Justifies `item = selected`, either as a decision root or by the
    /// sibling removals exact-one requires for an implied singleton.
    fn require_positive(
        &mut self,
        graph: &PreparedConflictGraph,
        selected: CandidateKey,
    ) -> Option<()> {
        let slot = selected.global_index();
        if self.positive_expanded[slot] {
            return Some(());
        }
        self.positive_expanded[slot] = true;
        self.touched_candidates.push(slot);
        let item = selected.item();
        if self.decided_of_item[item.index()] == Some(selected) {
            self.nogood.push(selected);
            return Some(());
        }
        for ordinal in initial_domain(graph, item).set_bits() {
            if ordinal != selected.index() {
                self.need(graph.index.candidate_key_at(item, ordinal)?);
            }
        }
        Some(())
    }

    /// Introduces the supports whose absence justifies a no-support removal.
    fn require_supports(
        &mut self,
        graph: &PreparedConflictGraph,
        removed: CandidateKey,
        support_item: ItemKey,
    ) -> Option<()> {
        let forbidden = graph.conflict_mask_words(removed.item(), removed.index(), support_item)?;
        let compatible: Vec<usize> = initial_domain(graph, support_item)
            .set_bits()
            .filter(|ordinal| !DomainMask::contains_words(forbidden, *ordinal))
            .collect();
        for ordinal in compatible {
            self.need(graph.index.candidate_key_at(support_item, ordinal)?);
        }
        Some(())
    }
}

/// Returns the domain of `item` at trail index zero, before any transition.
///
/// Preparation has already applied self-conflict removals, so a candidate
/// absent here never entered search and needs no explanation.
fn initial_domain(graph: &PreparedConflictGraph, item: ItemKey) -> DomainMask {
    graph.domains[item.index()].mask()
}
