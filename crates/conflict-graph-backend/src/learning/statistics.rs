// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Conflict-analysis counters, the derived-arity histogram, and the retained
//! clauses projected into public candidate identities.
//!
//! The arity histogram is the measurement this increment exists to produce.
//! The decision cut resolves every premise back to branching constraints, so a
//! clause wider than the size bound is a conflict the engine cannot reuse
//! without a clause store; counting those is what decides whether building one
//! is worth it.

#![allow(
    clippy::redundant_pub_crate,
    reason = "the dense accumulation is crate-internal but shared with the engine"
)]

use constraint_solver_model::{
    CandidateRef, candidate_selection::backend_index::CandidateKey,
    candidate_selection::backend_index::CandidateSelectionIndex,
};
use serde::{Deserialize, Serialize};

/// Deterministic conflict-analysis work for one traversal.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    Serialize,
    Deserialize,
    bon::Builder,
)]
pub struct LearnedNogoodWork {
    #[builder(default)]
    /// Conflicts handed to conflict analysis. Equals the traversal's
    /// `empty_domain_prunes` whenever learning is enabled, because analysis
    /// deliberately does not share the retained contradiction's first-wins
    /// policy.
    pub conflicts_analyzed: u64,
    #[builder(default)]
    /// Decision cuts successfully derived.
    pub nogoods_derived: u64,
    #[builder(default)]
    /// Derivations abandoned because the chain was not antecedent-closed.
    pub incomplete_analyses: u64,
    #[builder(default)]
    /// Unit clauses retained.
    pub retained_unit: u64,
    #[builder(default)]
    /// Binary clauses retained.
    pub retained_binary: u64,
    #[builder(default)]
    /// Clauses discarded because their arity exceeded the size bound.
    pub discarded_over_bound: u64,
    #[builder(default)]
    /// Clauses discarded because an equal or subsuming clause was retained.
    pub discarded_duplicate: u64,
    #[builder(default)]
    /// Cuts that named no decision, so the conflict holds at the root.
    pub discarded_vacuous: u64,
    #[builder(default)]
    /// Cuts occupying exactly the first `k` decision levels.
    ///
    /// Depth-first traversal over a static order enumerates each assignment of
    /// the levels above a given level once, so a prefix-shaped cut refutes a
    /// combination that will never recur. Retaining it cannot reduce work, at
    /// any arity and under any application scheme; its value is a backjump
    /// target, not a stored clause.
    pub prefix_shaped_cuts: u64,
    #[builder(default)]
    /// Cuts that skip a decision level shallower than their deepest literal.
    ///
    /// These are the only cuts a retained clause can ever fire on, because the
    /// skipped level can advance while the rest of the cut still holds.
    pub gapped_cuts: u64,
    #[builder(default)]
    /// Candidate trials skipped because a retained clause refuted them.
    pub branch_prunes: u64,
}

/// One retained learned clause, in stable public candidate identities.
///
/// The conjunction of these assignments admits no solution; the stored
/// constraint is their disjoint negation.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct LearnedNogoodClause {
    literals: Box<[CandidateRef]>,
}

impl LearnedNogoodClause {
    /// Returns the refuted assignments, ordered by public identity.
    #[must_use]
    pub fn literals(&self) -> &[CandidateRef] {
        &self.literals
    }
}

/// Everything one traversal learned, addressed by public identities.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LearnedNogoodStatistics {
    work: LearnedNogoodWork,
    arity_histogram: Vec<u64>,
    retained_clauses: Vec<LearnedNogoodClause>,
}

impl LearnedNogoodStatistics {
    /// Returns the deterministic counters.
    #[must_use]
    pub const fn work(&self) -> &LearnedNogoodWork {
        &self.work
    }

    /// Returns how many derived cuts had each arity, indexed by arity.
    #[must_use]
    pub fn arity_histogram(&self) -> &[u64] {
        &self.arity_histogram
    }

    /// Returns the clauses the store kept and applied.
    #[must_use]
    pub fn retained_clauses(&self) -> &[LearnedNogoodClause] {
        &self.retained_clauses
    }
}

/// In-engine accumulation over dense candidate keys.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct DenseLearnedNogoodStatistics {
    work: LearnedNogoodWork,
    arity_histogram: Vec<u64>,
    retained_clauses: Vec<Box<[CandidateKey]>>,
}

impl DenseLearnedNogoodStatistics {
    pub(crate) fn observe_conflict(&mut self) {
        self.work.conflicts_analyzed = self.work.conflicts_analyzed.saturating_add(1);
    }

    pub(crate) fn observe_incomplete_analysis(&mut self) {
        self.work.incomplete_analyses = self.work.incomplete_analyses.saturating_add(1);
    }

    pub(crate) fn observe_derivation(&mut self, nogood: &[CandidateKey], prefix_shaped: bool) {
        self.work.nogoods_derived = self.work.nogoods_derived.saturating_add(1);
        if prefix_shaped {
            self.work.prefix_shaped_cuts = self.work.prefix_shaped_cuts.saturating_add(1);
        } else {
            self.work.gapped_cuts = self.work.gapped_cuts.saturating_add(1);
        }
        let arity = nogood.len();
        if self.arity_histogram.len() <= arity {
            self.arity_histogram.resize(arity + 1, 0_u64);
        }
        self.arity_histogram[arity] = self.arity_histogram[arity].saturating_add(1);
    }

    pub(crate) fn observe_retained_unit(&mut self, nogood: &[CandidateKey]) {
        self.work.retained_unit = self.work.retained_unit.saturating_add(1);
        self.retained_clauses.push(nogood.into());
    }

    pub(crate) fn observe_retained_binary(&mut self, nogood: &[CandidateKey]) {
        self.work.retained_binary = self.work.retained_binary.saturating_add(1);
        self.retained_clauses.push(nogood.into());
    }

    pub(crate) fn observe_over_bound(&mut self) {
        self.work.discarded_over_bound = self.work.discarded_over_bound.saturating_add(1);
    }

    pub(crate) fn observe_duplicate(&mut self) {
        self.work.discarded_duplicate = self.work.discarded_duplicate.saturating_add(1);
    }

    pub(crate) fn observe_vacuous(&mut self) {
        self.work.discarded_vacuous = self.work.discarded_vacuous.saturating_add(1);
    }

    pub(crate) fn observe_prune(&mut self) {
        self.work.branch_prunes = self.work.branch_prunes.saturating_add(1);
    }

    /// Projects dense keys into public candidate references.
    ///
    /// A clause whose literals do not all resolve is dropped rather than
    /// truncated: a partial clause would be a stronger claim than the one that
    /// was derived.
    ///
    /// Literals are ordered by **public identity**, not by the dense global
    /// ordinal they were derived with. Dense ordinals follow source order, so
    /// sorting by them would make an equivalent model that lists its items in
    /// a different order report the same clause with its literals transposed.
    pub(crate) fn project(self, index: &CandidateSelectionIndex) -> LearnedNogoodStatistics {
        let mut retained_clauses = Vec::with_capacity(self.retained_clauses.len());
        for clause in self.retained_clauses {
            let projected: Option<Vec<CandidateRef>> = clause
                .iter()
                .map(|candidate| index.try_candidate_ref(*candidate))
                .collect();
            if let Some(mut literals) = projected {
                literals.sort_by(|left, right| {
                    left.item
                        .cmp(&right.item)
                        .then_with(|| left.candidate.cmp(&right.candidate))
                });
                retained_clauses.push(LearnedNogoodClause {
                    literals: literals.into_boxed_slice(),
                });
            }
        }
        LearnedNogoodStatistics {
            work: self.work,
            arity_histogram: self.arity_histogram,
            retained_clauses,
        }
    }
}
