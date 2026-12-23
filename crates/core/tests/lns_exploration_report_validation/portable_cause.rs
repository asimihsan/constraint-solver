// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Cause transport from the report checker to the model-only reader.

#![expect(
    clippy::expect_used,
    reason = "failed proof obligations identify the fixture"
)]

#[cfg(target_arch = "wasm32")]
#[path = "../../../model/tests/support/exploration_phase_cause_wire.rs"]
mod wire;

use serde_json::{Value, json};

use super::{accepted_phase, timeout_phase};
use constraint_solver_core::{LnsExplorationPhaseReport, LnsExplorationProbeOutcome};
use constraint_solver_model::LnsExplorationPhaseValidationError;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test::wasm_bindgen_test]
fn firefox_model_reader_preserves_and_checks_phase_causes() {
    wire::exercise_wire();
    wire::exercise_invalid_wire();
}

fn transported(report: &LnsExplorationPhaseReport) -> Value {
    let failure = report.validate().expect_err("mutant must refuse");
    let bytes = serde_json::to_vec(&failure).expect("cause serializes directly");
    let loaded: LnsExplorationPhaseValidationError =
        serde_json::from_slice(&bytes).expect("model reader accepts checker output");
    assert_eq!(
        failure, loaded,
        "the model reader must retain the whole cause"
    );
    serde_json::from_slice(&bytes).expect("wire is JSON")
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn checker_preserves_contextual_cause_operands_in_transit() {
    let mut shape = timeout_phase();
    shape.max_sequence_depth = 0;
    assert_eq!(
        transported(&shape),
        json!({
            "kind":"sequence-shape",
            "operands":{"probeIndex":0_u64,"sequenceDepth":1_u64,"keySteps":1_u64,"reportSteps":1_u64}
        }),
        "keep the checker cause whose depth limit is outside the wire record",
    );

    let mut rank = accepted_phase(LnsExplorationProbeOutcome::Committed);
    let first = &mut rank.probes[0].steps[0].candidate_evaluations[0];
    first.repair_pool_rank = u64::MAX;
    first.proposal_origin.repair_pool_rank = u64::MAX;
    assert_eq!(
        transported(&rank),
        json!({
            "kind":"candidate-rank-order",
            "operands":{"probeIndex":0_u64,"stepIndex":0_u64,"previous":0_u64,"actual":u64::MAX}
        }),
        "keep the invalid initial rank at the full integer width",
    );

    let mut attempt = timeout_phase();
    let configured = attempt.operator_repeat_attempts;
    attempt.probes[0].steps[0].attempt_index = configured;
    attempt.probes[0].sequence_key.steps[0].attempt_index = configured;
    assert_eq!(
        transported(&attempt),
        json!({
            "kind":"attempt-out-of-range",
            "operands":{"probeIndex":0_u64,"stepIndex":0_u64,"attemptIndex":configured,"configured":configured}
        }),
        "the configured attempt bound itself is out of range",
    );
}

#[cfg(not(target_arch = "wasm32"))]
::proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config {
        cases: 48,
        rng_seed: proptest::test_runner::RngSeed::Fixed(542),
        ..proptest::test_runner::Config::default()
    })]

    #[test]
    fn checker_to_model_preserves_first_failure_and_operands(
        probe_index in 1_usize..24,
        step_index in 1_usize..24,
        bad_depth in 2_usize..24,
        candidate_count in 1_usize..24,
        coverage in 1_u32..24,
        excess in 0_u32..24,
    ) {
        // Expose one more checker rule after each repair of an earlier defect.
        let mut report = timeout_phase();
        report.max_sequence_depth = 1;
        report.operator_repeat_attempts = coverage;
        let attempt_index = coverage + excess;
        let probe = &mut report.probes[0];
        probe.probe_index = probe_index;
        probe.sequence_depth = bad_depth;
        probe.sequence_key.steps[0].attempt_index = attempt_index;
        probe.steps[0].step_index = step_index;
        probe.steps[0].attempt_index = attempt_index;
        probe.steps[0].candidate_count = candidate_count;

        assert_eq!(transported(&report), json!({
            "kind":"probe-index-order","operands":{"expected":0_u64,"actual":probe_index}
        }), "probe order is checked first");
        report.probes[0].probe_index = 0;
        assert_eq!(transported(&report), json!({
            "kind":"sequence-shape",
            "operands":{"probeIndex":0_u64,"sequenceDepth":bad_depth,"keySteps":1_u64,"reportSteps":1_u64}
        }), "sequence shape precedes step validation");
        report.probes[0].sequence_depth = 1;
        assert_eq!(transported(&report), json!({
            "kind":"step-index-order",
            "operands":{"probeIndex":0_u64,"expected":0_u64,"actual":step_index}
        }), "step order precedes attempt coverage");
        report.probes[0].steps[0].step_index = 0;
        assert_eq!(transported(&report), json!({
            "kind":"attempt-out-of-range",
            "operands":{"probeIndex":0_u64,"stepIndex":0_u64,"attemptIndex":attempt_index,"configured":coverage}
        }), "attempt coverage precedes candidate evaluation");
        report.probes[0].sequence_key.steps[0].attempt_index = 0;
        report.probes[0].steps[0].attempt_index = 0;
        assert_eq!(transported(&report), json!({
            "kind":"candidate-count-mismatch",
            "operands":{"probeIndex":0_u64,"stepIndex":0_u64,"count":candidate_count,"evaluations":0_u64}
        }), "the final defect retains its observed candidate count");
        report.probes[0].steps[0].candidate_count = 0;
        assert!(report.validate().is_ok(), "repairing each mutation restores validity");
    }
}
