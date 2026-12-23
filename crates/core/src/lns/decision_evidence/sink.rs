// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! LNS-specific adapters for the generic evidence-stream substrate.
//!
//! Retention accounting, bounded projection, and append-first recording are
//! generic evidence mechanics and live in [`evidence_stream`]. This module
//! keeps only the inert LNS event adapter required by disabled observation.

use super::LnsDecisionEvent;
/// Inert zero-sized sink used by disabled mode.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DisabledLnsDecisionEventSink;

impl evidence_stream::Sink<LnsDecisionEvent> for DisabledLnsDecisionEventSink {
    fn retain(&mut self, _event: &LnsDecisionEvent) -> bool {
        false
    }
}
