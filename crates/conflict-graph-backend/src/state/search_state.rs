// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The solve-local mutable state: domains, trail, agenda, and restoration.
//!
//! A **leaf** module on purpose. Rust privacy is per-module-and-descendants, so
//! a private field declared beside its tests is private to everyone except its
//! tests — and `empty_domains` is exact only while `replace_domain` and
//! `restore` are the sole writers of `domains`. Nothing is a descendant of this
//! module, so nothing can be a third writer.

#![allow(
    clippy::redundant_pub_crate,
    reason = "the leaf module is private; its items are crate-visible through the parent"
)]

use constraint_solver_model::{
    CandidateSelectionSearchWork,
    candidate_selection::backend_index::{CandidateKey, ItemKey},
};

use super::agenda::{AgendaWorkspace, QueueTrailEntry};
use super::domain::{DomainState, DomainStateKind};
use super::logical::{DenseContradiction, DenseLogicalTransition};
use super::{DomainChange, RestorationFailure, StateMark, TrailEntry};

/// Search state owns every mutable transition and can restore to a fixpoint
/// mark exactly. The queue is intentionally private to prevent stale pending
/// singleton work from escaping a branch.
#[derive(Debug)]
pub(crate) struct SearchState {
    /// Private on purpose.
    ///
    /// [`Self::empty_domains`] is exact only while every write goes through
    /// [`Self::replace_domain`] or [`Self::restore`]. A `pub(crate)` field is
    /// an invitation to a third writer, and a third writer turns the count
    /// from a fact into an opinion — one whose drift silently either misses a
    /// contradiction or refuses a feasible state. Readers use
    /// [`Self::domain`] and [`Self::domains`].
    domains: Vec<DomainState>,
    pub(crate) trail: Vec<TrailEntry>,
    agenda: AgendaWorkspace,
    logical_trail: Vec<DenseLogicalTransition>,
    pub(crate) work: CandidateSelectionSearchWork,
    /// How many domains are currently empty.
    ///
    /// Maintained by the two functions that may change a domain —
    /// [`Self::replace_domain`] and [`Self::restore`] — so the propagation loop
    /// can ask "is anything contradictory?" without scanning every domain after
    /// every arc revision. Private on purpose: an exact count with two writers
    /// is a count with one authority; a third writer would make it an opinion.
    empty_domains: usize,
}

impl SearchState {
    pub(crate) fn new(domains: Vec<DomainState>, queue_order: Vec<usize>) -> Self {
        let empty_domains = domains.iter().filter(|domain| domain.is_empty()).count();
        let mut state = Self {
            agenda: AgendaWorkspace::new(domains.len()),
            domains,
            trail: Vec::new(),
            logical_trail: Vec::new(),
            work: CandidateSelectionSearchWork::default(),
            empty_domains,
        };
        for item in queue_order {
            if state.domains[item].pending_state() {
                state.agenda.enqueue(item);
            }
        }
        state
    }

    pub(crate) fn mark(&self) -> Result<StateMark, RestorationFailure> {
        if self.has_pending_queue() {
            return Err(RestorationFailure::QueueNotEmpty {
                len: self.agenda.queue.len(),
            });
        }
        if let Some(item) = self
            .domains
            .iter()
            .position(|domain| domain.kind() == DomainStateKind::SingletonPending)
        {
            return Err(RestorationFailure::PendingDomain { item });
        }
        Ok(self.raw_mark())
    }

    const fn raw_mark(&self) -> StateMark {
        StateMark {
            domain_trail: self.trail.len(),
            queue_trail: self.agenda.trail.len(),
            logical_trail: self.logical_trail.len(),
        }
    }

    pub(crate) fn begin_decision(
        &mut self,
        selected: CandidateKey,
        siblings: impl IntoIterator<Item = CandidateKey>,
    ) {
        let active = self.domains[selected.item().index()].mask();
        self.logical_trail
            .push(DenseLogicalTransition::Decision { selected });
        self.logical_trail.extend(
            siblings
                .into_iter()
                .filter(|removed| *removed != selected && active.contains(removed.index()))
                .map(|removed| DenseLogicalTransition::ExactOneElimination { selected, removed }),
        );
    }

    pub(crate) fn record_pair_conflict(&mut self, selected: CandidateKey, removed: CandidateKey) {
        self.logical_trail
            .push(DenseLogicalTransition::PairConflictElimination { selected, removed });
    }

    pub(crate) fn record_no_support(&mut self, removed: CandidateKey, support_item: ItemKey) {
        self.logical_trail
            .push(DenseLogicalTransition::NoSupportElimination {
                removed,
                support_item,
            });
    }

    /// Returns the root-to-here derivation.
    ///
    /// [`Self::restore`] truncates this vector, so at any conflict it holds
    /// exactly the transitions on the current path and every premise appears
    /// earlier than the transition that consumed it. Conflict analysis needs
    /// no trail of its own.
    pub(crate) fn logical_trail(&self) -> &[DenseLogicalTransition] {
        &self.logical_trail
    }

    pub(crate) fn seal_contradiction(
        &self,
        contradicted_item: usize,
    ) -> Option<DenseContradiction> {
        let (first_transition, remaining_transitions) = self.logical_trail.split_first()?;
        Some(DenseContradiction {
            contradicted_item,
            first_transition: *first_transition,
            remaining_transitions: remaining_transitions.to_vec(),
        })
    }

    pub(crate) fn enqueue(&mut self, item: usize) {
        self.agenda.enqueue(item);
    }

    pub(crate) fn has_pending_queue(&self) -> bool {
        self.agenda.has_pending()
    }

    pub(crate) fn pop_front(&mut self) -> Option<usize> {
        self.agenda.pop_front()
    }

    pub(crate) fn clear_queue(&mut self) {
        self.agenda.clear();
    }

    /// Replaces one domain and trails it exactly once. No agenda is selected
    /// here; the caller owns propagation scheduling policy.
    pub(crate) fn replace_domain(
        &mut self,
        item: usize,
        next: DomainState,
    ) -> Option<DomainChange> {
        if self.domains[item] == next {
            return None;
        }
        let previous = std::mem::replace(&mut self.domains[item], next);
        let installed = &self.domains[item];
        let change = DomainChange::new(item, &previous, installed);
        self.observe_emptiness(previous.is_empty(), installed.is_empty());
        self.trail.push(TrailEntry { item, previous });
        self.work
            .observe_maximum_trail_depth(u64::try_from(self.trail.len()).unwrap_or(u64::MAX));
        Some(change)
    }

    /// Borrows one item's domain.
    #[must_use]
    pub(crate) fn domain(&self, item: usize) -> &DomainState {
        &self.domains[item]
    }

    /// Borrows every domain, in dense item order.
    #[must_use]
    pub(crate) fn domains(&self) -> &[DomainState] {
        &self.domains
    }

    /// Returns whether any domain is currently empty.
    ///
    /// O(1). The previous formulation scanned every domain after every arc
    /// revision, which on `n-queens-12` meant 35,377 full scans per solve.
    #[must_use]
    pub(crate) const fn has_empty_domain(&self) -> bool {
        self.empty_domains > 0
    }

    /// Records one domain's transition across the empty boundary.
    fn observe_emptiness(&mut self, was_empty: bool, is_empty: bool) {
        match (was_empty, is_empty) {
            (false, true) => self.empty_domains = self.empty_domains.saturating_add(1),
            (true, false) => self.empty_domains = self.empty_domains.saturating_sub(1),
            (false, false) | (true, true) => {}
        }
    }

    /// Enqueues a pending singleton after a successful replacement.
    pub(crate) fn schedule_singleton(&mut self, change: &DomainChange) {
        if change.after_kind == DomainStateKind::SingletonPending {
            self.enqueue(change.item);
        }
    }

    /// Rewinds only mutations after `mark`; queue state is replayed from its
    /// append-only trail instead of rebuilt by scanning every domain.
    pub(crate) fn restore(&mut self, mark: StateMark) -> Result<(), RestorationFailure> {
        if mark.domain_trail > self.trail.len() {
            return Err(RestorationFailure::DomainMarkBeyondTrail {
                mark: mark.domain_trail,
                trail: self.trail.len(),
            });
        }
        if mark.queue_trail > self.agenda.trail.len() {
            return Err(RestorationFailure::QueueMarkBeyondTrail {
                mark: mark.queue_trail,
                trail: self.agenda.trail.len(),
            });
        }
        if mark.logical_trail > self.logical_trail.len() {
            return Err(RestorationFailure::LogicalMarkBeyondTrail {
                mark: mark.logical_trail,
                trail: self.logical_trail.len(),
            });
        }
        while self.agenda.trail.len() > mark.queue_trail {
            let entry =
                self.agenda
                    .trail
                    .pop()
                    .ok_or(RestorationFailure::QueueMarkBeyondTrail {
                        mark: mark.queue_trail,
                        trail: self.agenda.trail.len(),
                    })?;
            match entry {
                QueueTrailEntry::Enqueued(item) => {
                    let removed = self.agenda.queue.pop_back();
                    if removed != Some(item) {
                        return Err(RestorationFailure::EnqueueMismatch {
                            expected: item,
                            observed: removed,
                        });
                    }
                    self.agenda.queued[item] = false;
                }
                QueueTrailEntry::Popped(item) => {
                    self.agenda.queue.push_front(item);
                    self.agenda.queued[item] = true;
                }
                QueueTrailEntry::Cleared(items) => {
                    if !self.agenda.queue.is_empty() {
                        return Err(RestorationFailure::QueueNotEmpty {
                            len: self.agenda.queue.len(),
                        });
                    }
                    for &item in &items {
                        self.agenda.queued[item] = true;
                    }
                    self.agenda.queue.extend(items);
                }
            }
        }
        while self.trail.len() > mark.domain_trail {
            let entry = self
                .trail
                .pop()
                .ok_or(RestorationFailure::DomainMarkBeyondTrail {
                    mark: mark.domain_trail,
                    trail: self.trail.len(),
                })?;
            let domain_count = self.domains.len();
            let domain =
                self.domains
                    .get_mut(entry.item)
                    .ok_or(RestorationFailure::DomainItemMissing {
                        item: entry.item,
                        domain_count,
                    })?;
            let was_empty = domain.is_empty();
            let is_empty = entry.previous.is_empty();
            *domain = entry.previous;
            // Written out rather than calling `observe_emptiness`, because the
            // domain slot is borrowed above; the transition is the same one.
            match (was_empty, is_empty) {
                (false, true) => self.empty_domains = self.empty_domains.saturating_add(1),
                (true, false) => self.empty_domains = self.empty_domains.saturating_sub(1),
                (false, false) | (true, true) => {}
            }
        }
        self.logical_trail.truncate(mark.logical_trail);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../state_tests.rs"]
mod tests;
