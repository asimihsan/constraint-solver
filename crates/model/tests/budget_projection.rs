// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Native wire checks for the model's retained budget projection.

/// Shared budget projection checks exercised natively.
#[path = "support/budget_projection.rs"]
pub mod laws;

#[test]
fn canonical_projection_round_trips() {
    laws::round_trips_canonical_budgets();
}

#[test]
fn invalid_projection_fails_direct_and_buffered() {
    laws::rejects_contradictions_and_malformed_operands();
}
