// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reusable solve-local inference agenda.

#[derive(Debug)]
pub(super) enum QueueTrailEntry {
    Enqueued(usize),
    Popped(usize),
    Cleared(Vec<usize>),
}

/// Queue state is separate from domain replacement so future arc agendas can
/// share the same solve-local workspace without changing domain authority.
#[derive(Debug)]
pub(super) struct AgendaWorkspace {
    pub(super) queue: std::collections::VecDeque<usize>,
    pub(super) trail: Vec<QueueTrailEntry>,
    pub(super) queued: Vec<bool>,
}

impl AgendaWorkspace {
    pub(super) fn new(domain_count: usize) -> Self {
        Self {
            queue: std::collections::VecDeque::new(),
            trail: Vec::new(),
            queued: vec![false; domain_count],
        }
    }

    pub(super) fn enqueue(&mut self, item: usize) {
        if !self.queued[item] {
            self.queue.push_back(item);
            self.queued[item] = true;
            self.trail.push(QueueTrailEntry::Enqueued(item));
        }
    }

    pub(super) fn has_pending(&self) -> bool {
        !self.queue.is_empty()
    }

    pub(super) fn pop_front(&mut self) -> Option<usize> {
        let item = self.queue.pop_front()?;
        debug_assert!(
            self.queued[item],
            "every queued item must be marked before removal"
        );
        self.queued[item] = false;
        self.trail.push(QueueTrailEntry::Popped(item));
        Some(item)
    }

    pub(super) fn clear(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let removed = self.queue.drain(..).collect::<Vec<_>>();
        for &item in &removed {
            self.queued[item] = false;
        }
        self.trail.push(QueueTrailEntry::Cleared(removed));
    }
}
