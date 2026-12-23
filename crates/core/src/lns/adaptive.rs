// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deterministic compound neighborhood selectors.

use super::{
    Neighborhood, NeighborhoodFeedback, NeighborhoodOutcomeKind, NeighborhoodSelector, ScoreDelta,
};
use crate::SelectorId;

const MIN_EFFECTIVE_WEIGHT: u32 = 1;
const MAX_EFFECTIVE_WEIGHT: u32 = 16;

/// Deterministic policy used by a compound neighborhood selector.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectorPolicy {
    /// Visit child selectors in registration order.
    Sequence,
    /// Visit child selectors with deterministic weighted round-robin tickets.
    Weighted,
}

/// Per-selector feedback counters used for evidence and tests.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SelectorStats {
    /// Number of neighborhoods selected from this slot.
    pub selected: u64,
    /// Number of attempts that produced a new best score.
    pub new_best: u64,
    /// Number of accepted improving attempts.
    pub accepted_improvement: u64,
    /// Number of accepted non-improving attempts.
    pub accepted_non_improvement: u64,
    /// Number of rejected repaired candidates.
    pub rejected: u64,
    /// Number of infeasible repair attempts.
    pub infeasible: u64,
    /// Number of unsupported repair attempts.
    pub unsupported: u64,
    /// Number of timed-out repair attempts.
    pub timeout: u64,
    /// Saturating per-level sums in the active score schema order.
    pub score_delta_sums: Vec<i64>,
}

impl SelectorStats {
    fn record(&mut self, feedback: &NeighborhoodFeedback) {
        match feedback.outcome {
            NeighborhoodOutcomeKind::NewBest => {
                self.new_best = self.new_best.saturating_add(1);
            }
            NeighborhoodOutcomeKind::AcceptedImprovement => {
                self.accepted_improvement = self.accepted_improvement.saturating_add(1);
            }
            NeighborhoodOutcomeKind::AcceptedNonImprovement => {
                self.accepted_non_improvement = self.accepted_non_improvement.saturating_add(1);
            }
            NeighborhoodOutcomeKind::Rejected | NeighborhoodOutcomeKind::RejectedByMemory => {
                self.rejected = self.rejected.saturating_add(1);
            }
            NeighborhoodOutcomeKind::Infeasible => {
                self.infeasible = self.infeasible.saturating_add(1);
            }
            NeighborhoodOutcomeKind::Unsupported | NeighborhoodOutcomeKind::BuildFailed => {
                self.unsupported = self.unsupported.saturating_add(1);
            }
            NeighborhoodOutcomeKind::Timeout => {
                self.timeout = self.timeout.saturating_add(1);
            }
        }
        if let Some(delta) = feedback.score_delta.as_ref() {
            self.record_delta(delta);
        }
    }

    fn record_delta(&mut self, delta: &ScoreDelta) {
        if self.score_delta_sums.len() < delta.values.len() {
            self.score_delta_sums.resize(delta.values.len(), 0);
        }
        for (sum, value) in self.score_delta_sums.iter_mut().zip(&delta.values) {
            *sum = sum.saturating_add(*value);
        }
    }
}

/// One registered selector inside a compound selector.
pub struct SelectorSlot<P> {
    id: SelectorId,
    selector: Box<dyn NeighborhoodSelector<P>>,
    effective_weight: u32,
    stats: SelectorStats,
}

impl<P> SelectorSlot<P> {
    /// Creates a selector slot with a stable ID and default weight.
    #[must_use]
    pub fn new<S>(selector_id: impl Into<SelectorId>, selector: S) -> Self
    where
        S: NeighborhoodSelector<P> + 'static,
    {
        let id = selector_id.into();
        assert!(
            !id.as_str().is_empty(),
            "neighborhood selector ID must not be empty"
        );
        Self {
            id,
            selector: Box::new(selector),
            effective_weight: MIN_EFFECTIVE_WEIGHT,
            stats: SelectorStats::default(),
        }
    }

    /// Sets the initial and effective weight, treating zero as one.
    #[must_use]
    pub const fn with_initial_weight(mut self, requested_weight: u32) -> Self {
        let effective_weight = if requested_weight == 0 {
            MIN_EFFECTIVE_WEIGHT
        } else if requested_weight > MAX_EFFECTIVE_WEIGHT {
            MAX_EFFECTIVE_WEIGHT
        } else {
            requested_weight
        };
        self.effective_weight = effective_weight;
        self
    }

    /// Returns this slot's stable selector ID.
    #[must_use]
    pub fn id(&self) -> &str {
        self.id.as_str()
    }

    /// Returns this slot's current effective weight.
    #[must_use]
    pub const fn effective_weight(&self) -> u32 {
        self.effective_weight
    }

    /// Returns this slot's feedback stats.
    #[must_use]
    pub const fn stats(&self) -> &SelectorStats {
        &self.stats
    }

    fn select(&mut self, problem: &P, iteration: u64, seed: u64) -> Option<Neighborhood> {
        let mut neighborhood = self.selector.select(problem, iteration, seed)?;
        neighborhood.selector_id = Some(self.id.clone());
        self.stats.selected = self.stats.selected.saturating_add(1);
        Some(neighborhood)
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback, policy: SelectorPolicy) {
        self.stats.record(feedback);
        self.selector.feedback(feedback);
        if policy == SelectorPolicy::Weighted {
            self.adjust_effective_weight(feedback);
            if feedback.archive_restored_state() {
                self.react_to_archive_restart();
            }
        }
    }

    fn adjust_effective_weight(&mut self, feedback: &NeighborhoodFeedback) {
        if feedback.outcome.produced_repair_candidate()
            || (matches!(&feedback.outcome, NeighborhoodOutcomeKind::Infeasible)
                && feedback.infeasible_core_is_explained())
        {
            self.effective_weight = self
                .effective_weight
                .saturating_add(1)
                .min(MAX_EFFECTIVE_WEIGHT);
        } else if feedback.outcome.timeout_or_no_candidate() {
            self.effective_weight = self
                .effective_weight
                .saturating_sub(1)
                .max(MIN_EFFECTIVE_WEIGHT);
        } else {
            // Infeasible repairs without selector-usable evidence keep their
            // current weight until later failure explanations can guide scope.
        }
    }

    fn react_to_archive_restart(&mut self) {
        self.effective_weight = self
            .effective_weight
            .saturating_sub(1)
            .max(MIN_EFFECTIVE_WEIGHT);
    }
}

/// Deterministic composition of multiple neighborhood selectors.
pub struct CompoundNeighborhoodSelector<P> {
    id: SelectorId,
    policy: SelectorPolicy,
    slots: Vec<SelectorSlot<P>>,
    sequence_cursor: usize,
    weighted_cursor: u32,
}

impl<P> CompoundNeighborhoodSelector<P> {
    /// Creates an empty compound selector using sequence policy.
    #[must_use]
    pub fn sequence(id: impl Into<SelectorId>) -> Self {
        Self::new(id, SelectorPolicy::Sequence)
    }

    /// Creates an empty compound selector using weighted policy.
    #[must_use]
    pub fn weighted(id: impl Into<SelectorId>) -> Self {
        Self::new(id, SelectorPolicy::Weighted)
    }

    fn new(id: impl Into<SelectorId>, policy: SelectorPolicy) -> Self {
        Self {
            id: id.into(),
            policy,
            slots: Vec::new(),
            sequence_cursor: 0,
            weighted_cursor: 0,
        }
    }

    /// Adds a selector slot.
    #[must_use]
    pub fn with_slot(mut self, slot: SelectorSlot<P>) -> Self {
        assert!(
            !self.has_slot(slot.id()),
            "duplicate neighborhood selector ID: {}",
            slot.id()
        );
        self.slots.push(slot);
        self
    }

    fn has_slot(&self, selector_id: &str) -> bool {
        self.slots
            .iter()
            .any(|slot| slot.id.as_str() == selector_id)
    }

    /// Returns feedback stats for a selector slot.
    #[must_use]
    pub fn stats(&self, selector_id: &str) -> Option<&SelectorStats> {
        self.slots
            .iter()
            .find(|slot| slot.id.as_str() == selector_id)
            .map(SelectorSlot::stats)
    }

    /// Returns the current effective weight for a selector slot.
    #[must_use]
    pub fn effective_weight(&self, selector_id: &str) -> Option<u32> {
        self.slots
            .iter()
            .find(|slot| slot.id.as_str() == selector_id)
            .map(SelectorSlot::effective_weight)
    }

    fn select_sequence(&mut self, problem: &P, iteration: u64, seed: u64) -> Option<Neighborhood> {
        for _attempt in 0..self.slots.len() {
            let slot_index = self.sequence_cursor;
            self.advance_sequence_cursor();
            if let Some(neighborhood) = self.slots[slot_index].select(problem, iteration, seed) {
                return Some(neighborhood.with_compound_reason(SelectionEvidence {
                    policy: SelectorPolicy::Sequence,
                    slot_index,
                    ticket: None,
                    weight: self.slots[slot_index].effective_weight(),
                    total_weight: self.total_effective_weight(),
                }));
            }
        }
        None
    }

    fn select_weighted(&mut self, problem: &P, iteration: u64, seed: u64) -> Option<Neighborhood> {
        let total_weight = self.total_effective_weight();
        self.normalize_weighted_cursor(total_weight);
        for _attempt in 0..total_weight {
            let ticket = self.weighted_cursor;
            self.advance_weighted_cursor(total_weight);
            if let Some(slot_index) = self.slot_index_for_ticket(ticket)
                && let Some(neighborhood) = self.slots[slot_index].select(problem, iteration, seed)
            {
                return Some(neighborhood.with_compound_reason(SelectionEvidence {
                    policy: SelectorPolicy::Weighted,
                    slot_index,
                    ticket: Some(ticket),
                    weight: self.slots[slot_index].effective_weight(),
                    total_weight,
                }));
            }
        }
        None
    }

    const fn advance_sequence_cursor(&mut self) {
        self.sequence_cursor = self.sequence_cursor.saturating_add(1);
        if self.sequence_cursor >= self.slots.len() {
            self.sequence_cursor = 0;
        }
    }

    const fn normalize_weighted_cursor(&mut self, total_weight: u32) {
        while self.weighted_cursor >= total_weight {
            self.weighted_cursor = self.weighted_cursor.saturating_sub(total_weight);
        }
    }

    const fn advance_weighted_cursor(&mut self, total_weight: u32) {
        self.weighted_cursor = self.weighted_cursor.saturating_add(1);
        if self.weighted_cursor >= total_weight {
            self.weighted_cursor = 0;
        }
    }

    fn total_effective_weight(&self) -> u32 {
        self.slots
            .iter()
            .fold(0, |total: u32, slot| {
                total.saturating_add(slot.effective_weight())
            })
            .max(MIN_EFFECTIVE_WEIGHT)
    }

    fn slot_index_for_ticket(&self, ticket: u32) -> Option<usize> {
        let mut remaining = ticket;
        for (slot_index, slot) in self.slots.iter().enumerate() {
            if remaining < slot.effective_weight {
                return Some(slot_index);
            }
            remaining -= slot.effective_weight;
        }
        None
    }

    fn advance_after_archive_restart(&mut self) {
        match self.policy {
            SelectorPolicy::Sequence => self.advance_sequence_cursor(),
            SelectorPolicy::Weighted => {
                let total_weight = self.total_effective_weight();
                self.advance_weighted_cursor(total_weight);
            }
        }
    }
}

impl<P> NeighborhoodSelector<P> for CompoundNeighborhoodSelector<P> {
    fn selector_id(&self) -> &str {
        self.id.as_str()
    }

    fn select(&mut self, problem: &P, iteration: u64, seed: u64) -> Option<Neighborhood> {
        if self.slots.is_empty() {
            return None;
        }
        match self.policy {
            SelectorPolicy::Sequence => self.select_sequence(problem, iteration, seed),
            SelectorPolicy::Weighted => self.select_weighted(problem, iteration, seed),
        }
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        let archive_restored_state = feedback.archive_restored_state();
        let Some(slot) = self.slots.iter_mut().find(|slot| {
            feedback
                .neighborhood
                .selector_id
                .as_ref()
                .is_some_and(|selector_id| selector_id == &slot.id)
        }) else {
            return;
        };
        slot.feedback(feedback, self.policy);
        if archive_restored_state {
            self.advance_after_archive_restart();
        }
    }
}

struct SelectionEvidence {
    policy: SelectorPolicy,
    slot_index: usize,
    ticket: Option<u32>,
    weight: u32,
    total_weight: u32,
}

trait CompoundReason {
    fn with_compound_reason(self, evidence: SelectionEvidence) -> Self;
}

impl CompoundReason for Neighborhood {
    fn with_compound_reason(mut self, evidence: SelectionEvidence) -> Self {
        let policy_label = match evidence.policy {
            SelectorPolicy::Sequence => "sequence",
            SelectorPolicy::Weighted => "weighted",
        };
        let ticket_label = evidence.ticket.map_or_else(
            || "ticket:none".to_owned(),
            |ticket| format!("ticket:{ticket}"),
        );
        let compound_reason = format!(
            "compound-policy:{policy_label};slot-index:{};{};slot-weight:{};total-weight:{}",
            evidence.slot_index, ticket_label, evidence.weight, evidence.total_weight
        );
        if self.reason.is_empty() {
            self.reason = compound_reason;
        } else {
            self.reason.push_str("; ");
            self.reason.push_str(&compound_reason);
        }
        self
    }
}
