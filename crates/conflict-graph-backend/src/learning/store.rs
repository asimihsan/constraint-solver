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
//! A Boolean vector stores unit clauses over dense candidate ordinals. Binary
//! mode adds a partner index. There is no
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
    /// Candidates refuted outright, indexed by dense global candidate ordinal.
    unit: Vec<bool>,
    /// Binary partners keyed by candidate ordinal, present only in binary mode.
    binary_partners: Option<Vec<Vec<CandidateKey>>>,
}

impl LearnedNogoodStore {
    pub(super) fn new(bound: NogoodSizeBound, candidate_count: usize) -> Self {
        Self {
            unit: vec![false; candidate_count],
            binary_partners: (bound == NogoodSizeBound::UnitAndBinary)
                .then(|| vec![Vec::new(); candidate_count]),
        }
    }

    /// Retains one derived clause, reporting what became of it.
    pub(super) fn insert(&mut self, literals: &[CandidateKey]) -> Insertion {
        match literals {
            [] => Insertion::Vacuous,
            [only] => self.insert_unit(*only),
            [left, right] => self.insert_binary(*left, *right),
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
        let Some(partners) = self.binary_partners.as_mut() else {
            return Insertion::OverBound;
        };
        let left_slot = left.global_index();
        let right_slot = right.global_index();
        if self.unit[left_slot] || self.unit[right_slot] {
            return Insertion::Duplicate;
        }
        if partners[left_slot].contains(&right) {
            return Insertion::Duplicate;
        }
        partners[left_slot].push(right);
        partners[right_slot].push(left);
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
        self.binary_partners.as_ref().is_some_and(|partners| {
            partners[slot]
                .iter()
                .any(|partner| domains[partner.item().index()].singleton() == Some(partner.index()))
        })
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn unit_only_store_omits_the_binary_partner_allocation() {
    use std::{hint::black_box, mem::size_of};

    let profiler = dhat::Profiler::builder().testing().build();
    let before = dhat::HeapStats::get();
    black_box(0_u64);
    let idle = dhat::HeapStats::get();
    assert_eq!(
        idle.total_blocks, before.total_blocks,
        "run this law in isolation"
    );

    let candidate_count = 129;
    let unit = LearnedNogoodStore::new(NogoodSizeBound::Unit, candidate_count);
    let after_unit = dhat::HeapStats::get();
    let binary = LearnedNogoodStore::new(NogoodSizeBound::UnitAndBinary, candidate_count);
    let after_binary = dhat::HeapStats::get();
    black_box((&unit, &binary));
    drop(profiler);

    let unit_bytes = after_unit.total_bytes - idle.total_bytes;
    let binary_bytes = after_binary.total_bytes - after_unit.total_bytes;
    assert_eq!(after_unit.total_blocks - idle.total_blocks, 1);
    assert_eq!(after_binary.total_blocks - after_unit.total_blocks, 2);
    let partner_bytes = u64::try_from(candidate_count * size_of::<Vec<CandidateKey>>()).unwrap();
    assert_eq!(binary_bytes - unit_bytes, partner_bytes);
}
