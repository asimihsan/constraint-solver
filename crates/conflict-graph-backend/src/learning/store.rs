// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The retained learned clauses and the branch-point filter that applies them.
//!
//! A retained clause is consulted only when the traversal is about to try a
//! candidate. That is forward checking on the recorded clauses (van Beek,
//! *Handbook of Constraint Programming* ch. 4, ¶53) rather than propagation,
//! and the restriction is deliberate: a learned removal routed through the
//! ordinary propagation path would record a `PairConflictElimination` whose
//! pair is not declared in the authored inventory, and public replay refuses
//! exactly that. Filtering a trial mutates no domain and appends no trail
//! entry, so no learned fact can reach a sealed proof.
//!
//! Storage is two slot arrays over dense candidate ordinals. There is no
//! capacity knob because there is nothing for one to bound: clauses are
//! deduplicated and hold at most two literals, so the retained set cannot
//! exceed the problem's own candidate-pair count.

use constraint_solver_model::candidate_selection::backend_index::CandidateKey;

use crate::state::DomainState;

use super::NogoodSizeBound;

/// What the store did with one derived clause.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Insertion {
    /// The cut named no decision: the conflict holds at the root.
    Vacuous,
    /// Retained as a value removal.
    Unit,
    /// Retained as a candidate pair.
    Binary,
    /// An equal or subsuming clause was already retained.
    Duplicate,
    /// Wider than the configured size bound, so nothing can propagate it.
    OverBound,
}

/// Learned clauses in the two shapes the engine can already act on.
///
/// **Scaling is bounded but unmeasured.** Deduplicated binary clauses over a
/// fixed candidate set are bounded by the problem's candidate-pair count, so
/// no capacity constant is needed — but that bound is `O(C^2)` partner entries,
/// and both insertion and every branch-point check scan a partner vector
/// linearly. The corpus reaches sixteen retained binaries, so it exercises
/// neither the memory nor the scan cost. Treat "the store needs no capacity
/// knob" as a statement about correctness, not about performance at scale: a
/// problem that actually retains a quadratic store needs a retention bound or
/// a different data structure, and increment B must decide that when it adds
/// the wider clause store. The policy is opt-in and defaults to disabled, so
/// nothing ships on the untested path today.
#[derive(Debug)]
pub(super) struct LearnedNogoodStore {
    bound: NogoodSizeBound,
    /// Candidates refuted outright, indexed by dense global candidate ordinal.
    unit: Vec<bool>,
    /// Binary partners of each candidate, indexed by the same ordinal.
    binary_partners: Vec<Vec<CandidateKey>>,
}

impl LearnedNogoodStore {
    pub(super) fn new(bound: NogoodSizeBound, candidate_count: usize) -> Self {
        Self {
            bound,
            unit: vec![false; candidate_count],
            binary_partners: vec![Vec::new(); candidate_count],
        }
    }

    /// Retains one derived clause, reporting what became of it.
    pub(super) fn insert(&mut self, literals: &[CandidateKey]) -> Insertion {
        match literals {
            [] => Insertion::Vacuous,
            [only] => self.insert_unit(*only),
            [left, right] if self.bound.max_arity() >= 2 => self.insert_binary(*left, *right),
            _ => Insertion::OverBound,
        }
    }

    fn insert_unit(&mut self, refuted: CandidateKey) -> Insertion {
        let slot = refuted.global_index();
        if self.unit[slot] {
            return Insertion::Duplicate;
        }
        self.unit[slot] = true;
        Insertion::Unit
    }

    fn insert_binary(&mut self, left: CandidateKey, right: CandidateKey) -> Insertion {
        let left_slot = left.global_index();
        let right_slot = right.global_index();
        if self.unit[left_slot] || self.unit[right_slot] {
            return Insertion::Duplicate;
        }
        if self.binary_partners[left_slot].contains(&right) {
            return Insertion::Duplicate;
        }
        self.binary_partners[left_slot].push(right);
        self.binary_partners[right_slot].push(left);
        Insertion::Binary
    }

    /// Returns whether a retained clause refutes selecting `candidate` here.
    ///
    /// A unit clause refutes it outright. A binary clause refutes it when its
    /// partner is already the only value left in its own item's domain, so
    /// the partner holds in every assignment below this node.
    pub(super) fn refutes(&self, candidate: CandidateKey, domains: &[DomainState]) -> bool {
        let slot = candidate.global_index();
        if self.unit[slot] {
            return true;
        }
        self.binary_partners[slot]
            .iter()
            .any(|partner| domains[partner.item().index()].singleton() == Some(partner.index()))
    }
}
