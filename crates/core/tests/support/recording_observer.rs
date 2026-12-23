// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Reusable observer fixture for public lifecycle forwarding assertions.

use constraint_solver_core::{LnsLifecycleEvent, LnsLifecycleObserver};

#[derive(Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "sibling contract modules share this fixture through their private test root"
)]
pub(super) struct RecordingObserver {
    events: Vec<LnsLifecycleEvent>,
}

impl RecordingObserver {
    pub(super) fn events(&self) -> &[LnsLifecycleEvent] {
        &self.events
    }
}

impl LnsLifecycleObserver for RecordingObserver {
    fn on_lifecycle_event(&mut self, event: &LnsLifecycleEvent) {
        self.events.push(event.clone());
    }
}
