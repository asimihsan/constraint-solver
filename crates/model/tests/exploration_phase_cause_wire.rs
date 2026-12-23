// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Native wire proof with only the model crate available.

#![cfg(not(target_arch = "wasm32"))]
#![expect(
    clippy::expect_used,
    reason = "fixture failures identify the wire contract"
)]

#[path = "support"]
mod tests {
    #[path = "exploration_phase_cause_wire.rs"]
    mod wire;

    #[test]
    fn model_only_reader_preserves_all_phase_cause_operands() {
        wire::exercise_wire();
    }

    #[test]
    fn model_only_reader_rejects_contradictory_and_malformed_phase_causes() {
        wire::exercise_invalid_wire();
    }
}
