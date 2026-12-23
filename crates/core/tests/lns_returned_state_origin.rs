// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Wire contracts for exact returned-state origin evidence.

#[path = "support/lns_repair_status.rs"]
mod lns_repair_status_fixture;
use lns_repair_status_fixture::built_status;
#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    EntityId, LNS_ITERATION_REPORT_SCHEMA_VERSION, LNS_REPORT_SCHEMA_VERSION, LnsBuiltRepairStatus,
    LnsDecisionExecutionContext, LnsEnvelopeDecodeError, LnsEvidenceKind,
    LnsExplorationPhaseDecision, LnsExplorationPhaseKind, LnsExplorationPhaseReport,
    LnsExplorationProbeOutcome, LnsExplorationProbeReport, LnsExplorationProbeStepReport,
    LnsExplorationSequenceKey, LnsExplorationSequenceStepKey, LnsIterationReport,
    LnsProposalOccurrenceIdentity, LnsReport, LnsReturnedStateOrigin, Neighborhood,
    RepairCapabilities, SearchOutcome, StateFingerprint, StopReason,
};

#[path = "support/lns_serde_compat_fixtures.rs"]
mod serde_compat_fixtures;

#[test]
fn proposal_origin_round_trips_fixed_width_coordinates() {
    let origin: constraint_solver_model::LnsReturnedStateOrigin =
        LnsReturnedStateOrigin::Proposal {
            occurrence: LnsProposalOccurrenceIdentity {
                outer_iteration: u64::from(u32::MAX) + 1,
                execution: LnsDecisionExecutionContext::Exploration(
                    LnsExplorationPhaseKind::Restart,
                ),
                phase_instance_ordinal: Some(7),
                trajectory_ordinal: Some(11),
                step_decision_ordinal: 13,
                proposal_ordinal: 17,
            },
        };
    let encoded = serde_json::to_value(&origin).expect("returned origin JSON");
    assert_eq!(encoded["origin"], serde_json::json!("proposal"));
    assert_eq!(
        encoded["occurrence"]["outer_iteration"],
        serde_json::json!(u64::from(u32::MAX) + 1)
    );
    assert_eq!(
        serde_json::from_value::<constraint_solver_model::LnsReturnedStateOrigin>(encoded)
            .expect("fixed-width returned origin round trip"),
        origin
    );
}

#[test]
fn report_decoder_rejects_a_missing_returned_origin() {
    let mut report =
        serde_json::to_value(serde_compat_fixtures::sample_report()).expect("sample report JSON");
    report
        .as_object_mut()
        .expect("report object")
        .remove("returned_state_origin");

    assert!(matches!(
        LnsReport::from_json(&serde_json::to_vec(&report).expect("report bytes")),
        Err(LnsEnvelopeDecodeError::InvalidJson { .. })
    ));
}
