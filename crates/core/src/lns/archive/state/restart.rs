// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Restart classification for selected archive entries.

use super::super::{
    options::LnsArchiveSelectionPolicy,
    report::{LnsArchiveRestartKind, LnsArchiveSelectionReason},
};
use super::{ArchivedState, LnsArchiveState, selection, sorting};
use crate::ReproducibleRng as _;

pub(super) fn kind<StateSnapshot>(
    entries: &[ArchivedState<StateSnapshot>],
    selected_index: usize,
) -> LnsArchiveRestartKind {
    let Some(best_index) = sorting::sorted_entry_indexes(entries).first().copied() else {
        return LnsArchiveRestartKind::Diversification;
    };
    if entries[selected_index].report.score == entries[best_index].report.score {
        LnsArchiveRestartKind::Intensification
    } else {
        LnsArchiveRestartKind::Diversification
    }
}

impl<StateSnapshot: Clone> LnsArchiveState<StateSnapshot> {
    pub(super) fn select_index(&mut self) -> Option<usize> {
        if self.entries.is_empty() {
            return None;
        }
        let sorted_indexes = sorting::sorted_entry_indexes(&self.entries);
        match self.options.selection_policy {
            LnsArchiveSelectionPolicy::BestScoreThenOldest => sorted_indexes.first().copied(),
            LnsArchiveSelectionPolicy::RoundRobinElite => {
                selection::normalize_cursor(&mut self.round_robin_cursor, sorted_indexes.len());
                let selected = sorted_indexes[self.round_robin_cursor];
                selection::advance_cursor(&mut self.round_robin_cursor, sorted_indexes.len());
                Some(selected)
            }
            LnsArchiveSelectionPolicy::SeededRandomElite => self
                .rng
                .choose_index(sorted_indexes.len())
                .map(|chosen| sorted_indexes[chosen]),
        }
    }

    pub(super) fn selection_reason(
        &self,
        selected_index: Option<usize>,
    ) -> LnsArchiveSelectionReason {
        LnsArchiveSelectionReason {
            policy: self.options.selection_policy,
            restart_kind: selected_index.map(|index| kind(&self.entries, index)),
            non_improving_iterations: self.non_improving_iterations,
            label: format!(
                "stagnation:{}",
                self.options.restart_after_non_improving_iterations
            ),
            rng: (self.options.selection_policy == LnsArchiveSelectionPolicy::SeededRandomElite)
                .then(|| self.rng.evidence()),
        }
    }
}
