// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Deserialization coverage for intentionally evolved LNS options and reports.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;
#[path = "support/lns_repair_status.rs"]
mod lns_repair_status_fixture;
use lns_repair_status_fixture::built_status;
#[path = "support/lns_serde_compat_fixtures.rs"]
mod serde_compat_fixtures;
use serde_compat_fixtures::{sample_report, sample_report_with_exploration};

#[path = "support/predecision_event_stream_fixture.rs"]
mod predecision_stream_fixture;

use constraint_solver_core::{
    CpSolveBudget, EntityId, LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION,
    LNS_ARCHIVE_REPORT_SCHEMA_VERSION, LNS_DECISION_STREAM_SCHEMA_VERSION,
    LNS_ITERATION_REPORT_SCHEMA_VERSION, LNS_REPORT_SCHEMA_VERSION, LnsAblationRunRecord,
    LnsArchiveOptions, LnsBuiltRepairStatus, LnsDecisionStreamError, LnsEnvelopeDecodeError,
    LnsEvidenceKind, LnsExplorationConfig, LnsExplorationPhaseDecision, LnsExplorationPhaseKind,
    LnsExplorationPhaseReport, LnsExplorationProbeOutcome, LnsExplorationProbeReport,
    LnsExplorationProbeStepReport, LnsExplorationSequenceKey, LnsExplorationSequenceStepKey,
    LnsFinalStatePolicy, LnsIterationReport, LnsMemoryOptions, LnsOptions, LnsReport, MoveKey,
    Neighborhood, OPERATOR_VISIT_EVENT_SCHEMA_VERSION, PREDECISION_EVENT_SCHEMA_VERSION,
    RepairCapabilities, RepairEvidence, RunMetadata, RunTier, SearchOutcome, StateFingerprint,
    StopReason, TabuKey,
};
use serde_json::Value;
use std::num::NonZeroU64;

#[path = "support/serde_json_helpers.rs"]
pub mod serde_json_helpers;

use serde_json_helpers::remove_required_object_key;

#[test]
fn archive_report_serialization_is_explicitly_versioned() {
    let archive = constraint_solver_core::LnsArchiveReport::default();
    let Ok(value) = serde_json::to_value(&archive) else {
        panic!("archive report should serialize");
    };

    assert_eq!(archive.schema_version, LNS_ARCHIVE_REPORT_SCHEMA_VERSION);
    assert_eq!(
        value["schema_version"],
        serde_json::json!(LNS_ARCHIVE_REPORT_SCHEMA_VERSION)
    );
}

#[test]
fn changed_report_envelopes_reject_stale_schema_versions() {
    let archive = constraint_solver_core::LnsArchiveReport::default();
    let mut archive_value = serde_json::to_value(archive).expect("archive JSON");
    archive_value["schema_version"] = serde_json::json!(LNS_ARCHIVE_REPORT_SCHEMA_VERSION - 1);
    archive_value
        .as_object_mut()
        .expect("archive object")
        .remove("status");
    assert_eq!(
        constraint_solver_core::LnsArchiveReport::from_json(
            &serde_json::to_vec(&archive_value).expect("archive bytes")
        ),
        Err(LnsEnvelopeDecodeError::UnsupportedVersion {
            envelope: "lns-archive-report",
            expected: LNS_ARCHIVE_REPORT_SCHEMA_VERSION,
            actual: LNS_ARCHIVE_REPORT_SCHEMA_VERSION - 1,
        })
    );

    let mut report_value = serde_json::to_value(sample_report()).expect("report JSON");
    report_value["schema_version"] = serde_json::json!(LNS_REPORT_SCHEMA_VERSION - 1);
    report_value["iterations"] = serde_json::json!("retired-shape");
    assert_eq!(
        LnsReport::from_json(&serde_json::to_vec(&report_value).expect("report bytes")),
        Err(LnsEnvelopeDecodeError::UnsupportedVersion {
            envelope: "lns-report",
            expected: LNS_REPORT_SCHEMA_VERSION,
            actual: LNS_REPORT_SCHEMA_VERSION - 1,
        })
    );
}

#[test]
fn ablation_run_record_decoder_rejects_stale_schema_and_unknown_fields() {
    let record = LnsAblationRunRecord::not_applicable(
        RunMetadata::new("run", "fixture", "source", 1, RunTier::Quick),
        "fixture",
        constraint_solver_core::LnsAblationMode::ExactCpOnly,
        "budget",
        "checker",
        constraint_solver_core::LnsAblationSkipReason::CheckerUnavailable,
    );
    let mut stale = serde_json::to_value(&record).expect("record JSON");
    stale["schema_version"] = serde_json::json!(LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION - 1);
    assert_eq!(
        LnsAblationRunRecord::from_json(&serde_json::to_vec(&stale).expect("record bytes")),
        Err(LnsEnvelopeDecodeError::UnsupportedVersion {
            envelope: "lns-ablation-run-record",
            expected: LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION,
            actual: LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION - 1,
        })
    );

    let mut unknown = serde_json::to_value(record).expect("record JSON");
    unknown["unexpected"] = serde_json::json!(true);
    assert!(matches!(
        LnsAblationRunRecord::from_json(&serde_json::to_vec(&unknown).expect("record bytes")),
        Err(LnsEnvelopeDecodeError::InvalidJson { .. })
    ));
}

#[test]
fn run_report_decoder_rejects_stale_nested_decision_stream_schema() {
    let mut report = sample_report();
    report.decision_stream = Some(predecision_stream_fixture::stream());
    let mut report_value = serde_json::to_value(report).expect("report JSON");
    report_value["decision_stream"] = serde_json::json!({
        "schema_version": LNS_DECISION_STREAM_SCHEMA_VERSION - 1,
        "run_id": "run:nested-version",
        "effective_config_id": "config:nested-version",
        "evidence_policy": constraint_solver_core::LnsEvidencePolicyConfig::default(),
        "events": [],
    });
    assert_eq!(
        LnsReport::from_json(&serde_json::to_vec(&report_value).expect("report bytes")),
        Err(LnsEnvelopeDecodeError::UnsupportedVersion {
            envelope: "lns-decision-stream",
            expected: LNS_DECISION_STREAM_SCHEMA_VERSION,
            actual: LNS_DECISION_STREAM_SCHEMA_VERSION - 1,
        })
    );

    let mut valid_report = sample_report();
    valid_report.decision_stream = Some(predecision_stream_fixture::stream());
    LnsReport::from_json(&serde_json::to_vec(&valid_report).expect("report bytes"))
        .expect("current nested schema");
}

#[test]
fn run_report_versions_a_retired_nested_stream_before_decoding_its_shape() {
    let mut report = sample_report();
    report.decision_stream = Some(predecision_stream_fixture::stream());
    let mut report_value = serde_json::to_value(report).expect("report JSON");
    let stream = &mut report_value["decision_stream"];
    stream["schema_version"] = serde_json::json!(LNS_DECISION_STREAM_SCHEMA_VERSION - 1);
    assert!(replace_first_key(
        stream,
        "repair_budget",
        serde_json::json!({"SearchCycleLimit": 7_u64})
    ));
    assert_eq!(
        LnsReport::from_json(&serde_json::to_vec(&report_value).expect("report bytes")),
        Err(LnsEnvelopeDecodeError::UnsupportedVersion {
            envelope: "lns-decision-stream",
            expected: LNS_DECISION_STREAM_SCHEMA_VERSION,
            actual: LNS_DECISION_STREAM_SCHEMA_VERSION - 1,
        })
    );
}

#[test]
fn run_report_decoder_rejects_stale_nested_iteration_schema() {
    let mut report_value = serde_json::to_value(sample_report()).expect("report JSON");
    report_value["iterations"][0]["schema_version"] =
        serde_json::json!(LNS_ITERATION_REPORT_SCHEMA_VERSION - 1);
    assert_eq!(
        LnsReport::from_json(&serde_json::to_vec(&report_value).expect("report bytes")),
        Err(LnsEnvelopeDecodeError::UnsupportedVersion {
            envelope: "lns-iteration-report",
            expected: LNS_ITERATION_REPORT_SCHEMA_VERSION,
            actual: LNS_ITERATION_REPORT_SCHEMA_VERSION - 1,
        })
    );

    report_value["iterations"][0]["schema_version"] =
        serde_json::json!(LNS_ITERATION_REPORT_SCHEMA_VERSION);
    LnsReport::from_json(&serde_json::to_vec(&report_value).expect("report bytes"))
        .expect("current nested iteration schema");
}

#[test]
fn run_report_decoder_revalidates_nested_operator_visit_schema() {
    let mut report = sample_report();
    report.decision_stream = Some(predecision_stream_fixture::stream());
    let mut value = serde_json::to_value(report).expect("report JSON");
    let event = value["decision_stream"]["events"]
        .as_array_mut()
        .expect("stream events")
        .iter_mut()
        .find(|event| event["event"] == "operator-visit")
        .expect("operator visit fixture");
    event["record"]["schema_version"] = serde_json::json!(OPERATOR_VISIT_EVENT_SCHEMA_VERSION - 1);
    let error = LnsReport::from_json(&serde_json::to_vec(&value).expect("report bytes"))
        .expect_err("stale operator visit must be rejected");
    let LnsEnvelopeDecodeError::InvalidDecisionStreamAuthority { source } = error else {
        panic!("nested stream failure should preserve its typed source");
    };
    assert!(matches!(
        *source,
        LnsDecisionStreamError::InvalidOperatorVisit { .. }
    ));
}

#[test]
fn run_report_decoder_revalidates_nested_predecision_schema() {
    let mut report = sample_report();
    report.decision_stream = Some(predecision_stream_fixture::stream());
    let mut value = serde_json::to_value(report).expect("report JSON");
    let event = value["decision_stream"]["events"]
        .as_array_mut()
        .expect("stream events")
        .iter_mut()
        .find(|event| event["event"] == "predecision")
        .expect("predecision fixture");
    event["record"]["record"]["schema_version"] =
        serde_json::json!(PREDECISION_EVENT_SCHEMA_VERSION - 1);
    let error = LnsReport::from_json(&serde_json::to_vec(&value).expect("report bytes"))
        .expect_err("stale predecision event must be rejected");
    assert!(matches!(
        error,
        LnsEnvelopeDecodeError::InvalidDecisionStreamAuthority { .. }
    ));
}

#[test]
fn run_report_decoder_rejects_stale_nested_archive_schema() {
    let mut value = serde_json::to_value(sample_report()).expect("report JSON");
    value["archive"]["schema_version"] = serde_json::json!(LNS_ARCHIVE_REPORT_SCHEMA_VERSION - 1);
    assert_eq!(
        LnsReport::from_json(&serde_json::to_vec(&value).expect("report bytes")),
        Err(LnsEnvelopeDecodeError::UnsupportedVersion {
            envelope: "lns-archive-report",
            expected: LNS_ARCHIVE_REPORT_SCHEMA_VERSION,
            actual: LNS_ARCHIVE_REPORT_SCHEMA_VERSION - 1,
        })
    );
}

#[test]
fn current_report_rejects_retired_scalar_budget_shape() {
    let mut report = sample_report();
    report.iterations[0].backend_evidence = vec![RepairEvidence::RepairBudget {
        budget: CpSolveBudget::search_cycle_limit(NonZeroU64::new(7).expect("nonzero")),
    }];
    let mut value = serde_json::to_value(report).expect("report JSON");
    value["iterations"][0]["backend_evidence"][0]["RepairBudget"]["budget"] =
        serde_json::json!({"SearchCycleLimit": 7_u64});
    let error = LnsReport::from_json(&serde_json::to_vec(&value).expect("report bytes"))
        .expect_err("current report must reject retired scalar budget");
    assert!(matches!(
        error,
        LnsEnvelopeDecodeError::InvalidJson {
            envelope: "lns-report",
            ..
        }
    ));
}

#[test]
fn current_report_requires_the_versioned_archive_envelope() {
    let mut value = serde_json::to_value(sample_report()).expect("report JSON");
    value
        .as_object_mut()
        .expect("report object")
        .remove("archive")
        .expect("archive field");

    let error = LnsReport::from_json(&serde_json::to_vec(&value).expect("report bytes"))
        .expect_err("current report must not synthesize missing archive evidence");
    assert_eq!(
        error,
        LnsEnvelopeDecodeError::InvalidSchemaVersion {
            envelope: "lns-archive-report",
            source: constraint_solver_core::LnsSchemaVersionError::Missing,
        }
    );
    serde_json::from_value::<LnsReport>(value)
        .expect_err("ordinary deserialization must also require the archive envelope");
}

#[test]
fn current_decision_stream_rejects_retired_scalar_budget_shape() {
    let stream = predecision_stream_fixture::stream();
    let mut value = serde_json::to_value(stream).expect("stream JSON");
    assert!(replace_first_key(
        &mut value,
        "repair_budget",
        serde_json::json!({"SearchCycleLimit": 7_u64})
    ));
    let error = constraint_solver_core::LnsDecisionStream::from_json(
        &serde_json::to_vec(&value).expect("stream bytes"),
    )
    .expect_err("current stream must reject retired scalar budget");
    assert!(matches!(
        error,
        LnsEnvelopeDecodeError::InvalidJson {
            envelope: "lns-decision-stream",
            ..
        }
    ));
}

fn replace_first_key(value: &mut Value, key: &str, replacement: Value) -> bool {
    match value {
        Value::Object(object) => {
            if let Some(slot) = object.get_mut(key) {
                *slot = replacement;
                true
            } else {
                object
                    .values_mut()
                    .any(|child| replace_first_key(child, key, replacement.clone()))
            }
        }
        Value::Array(array) => array
            .iter_mut()
            .any(|child| replace_first_key(child, key, replacement.clone())),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
    }
}

#[test]
fn lns_options_without_memory_deserializes_to_disabled_memory() {
    let Ok(mut value) = serde_json::to_value(LnsOptions::synthetic(7, 3).with_tabu_tenure(2))
    else {
        panic!("expected options to serialize");
    };
    assert!(remove_required_object_key(&mut value, "memory"));

    let Ok(decoded) = serde_json::from_value::<LnsOptions>(value) else {
        panic!("expected old options without memory to deserialize");
    };

    assert_eq!(decoded.memory, LnsMemoryOptions::disabled());
}

#[test]
fn lns_options_without_final_state_policy_deserializes_to_last_accepted() {
    let Ok(mut value) = serde_json::to_value(
        LnsOptions::synthetic(7, 3).with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
    ) else {
        panic!("expected options to serialize");
    };
    assert!(remove_required_object_key(&mut value, "final_state_policy"));

    let Ok(decoded) = serde_json::from_value::<LnsOptions>(value) else {
        panic!("expected old options without final-state policy to deserialize");
    };

    assert_eq!(
        decoded.final_state_policy,
        LnsFinalStatePolicy::LastAccepted
    );
}

#[test]
fn lns_options_without_archive_deserializes_to_disabled_archive() {
    let Ok(mut value) = serde_json::to_value(LnsOptions::synthetic(7, 3)) else {
        panic!("expected options to serialize");
    };
    assert!(remove_required_object_key(&mut value, "archive"));

    let Ok(decoded) = serde_json::from_value::<LnsOptions>(value) else {
        panic!("expected old options without archive to deserialize");
    };

    assert_eq!(decoded.archive, LnsArchiveOptions::disabled());
}

#[test]
fn lns_options_without_exploration_repeat_attempts_deserializes_to_production_default() {
    let Ok(mut value) = serde_json::to_value(
        LnsOptions::synthetic(7, 3)
            .with_exploration(LnsExplorationConfig::disabled().with_startup_iterations(1)),
    ) else {
        panic!("expected options to serialize");
    };
    let Some(exploration) = value.get_mut("exploration") else {
        panic!("expected exploration options object");
    };
    assert!(remove_required_object_key(
        exploration,
        "operator_repeat_attempts"
    ));

    let Ok(decoded) = serde_json::from_value::<LnsOptions>(value) else {
        panic!("expected old options without exploration repeat attempts to deserialize");
    };

    assert_eq!(decoded.exploration.operator_repeat_attempts, 2);
}

#[test]
fn lns_report_without_iteration_memory_deserializes_to_no_memory_evidence() {
    let Ok(mut value) = serde_json::to_value(sample_report()) else {
        panic!("expected report to serialize");
    };
    let Some(iterations) = value.get_mut("iterations").and_then(Value::as_array_mut) else {
        panic!("expected report iterations array");
    };
    let Some(first_iteration) = iterations.first_mut() else {
        panic!("expected at least one iteration");
    };
    assert!(remove_required_object_key(first_iteration, "memory"));

    let Ok(decoded) = serde_json::from_value::<LnsReport>(value) else {
        panic!("expected old report without iteration memory to deserialize");
    };

    assert_eq!(decoded.iterations.len(), 1);
    assert_eq!(decoded.iterations[0].memory, None);
}

#[test]
fn lns_report_without_failure_explanation_deserializes_to_no_explanation() {
    let Ok(mut value) = serde_json::to_value(sample_report()) else {
        panic!("expected report to serialize");
    };
    let Some(iterations) = value.get_mut("iterations").and_then(Value::as_array_mut) else {
        panic!("expected report iterations array");
    };
    let Some(first_iteration) = iterations.first_mut() else {
        panic!("expected at least one iteration");
    };
    assert!(remove_required_object_key(
        first_iteration,
        "failure_explanation"
    ));

    let Ok(decoded) = serde_json::from_value::<LnsReport>(value) else {
        panic!("expected old report without failure explanation to deserialize");
    };

    assert_eq!(decoded.iterations.len(), 1);
    assert_eq!(decoded.iterations[0].failure_explanation, None);
}

#[test]
fn lns_report_without_neighborhood_expansions_deserializes_to_empty_expansions() {
    let Ok(mut value) = serde_json::to_value(sample_report()) else {
        panic!("expected report to serialize");
    };
    let Some(iterations) = value.get_mut("iterations").and_then(Value::as_array_mut) else {
        panic!("expected report iterations array");
    };
    let Some(first_iteration) = iterations.first_mut() else {
        panic!("expected at least one iteration");
    };
    let Some(neighborhood) = first_iteration.get_mut("neighborhood") else {
        panic!("expected iteration neighborhood object");
    };
    assert!(remove_required_object_key(neighborhood, "expansions"));

    let Ok(decoded) = serde_json::from_value::<LnsReport>(value) else {
        panic!("expected old report without neighborhood expansions to deserialize");
    };

    assert_eq!(decoded.iterations.len(), 1);
    assert_eq!(
        decoded.iterations[0].neighborhood.expansions,
        Vec::<constraint_solver_core::NeighborhoodExpansion>::new()
    );
}

#[test]
fn lns_report_without_candidate_evaluations_deserializes_to_empty_evidence() {
    let Ok(mut value) = serde_json::to_value(sample_report()) else {
        panic!("expected report to serialize");
    };
    let Some(iterations) = value.get_mut("iterations").and_then(Value::as_array_mut) else {
        panic!("expected report iterations array");
    };
    let Some(first_iteration) = iterations.first_mut() else {
        panic!("expected at least one iteration");
    };
    assert!(remove_required_object_key(
        first_iteration,
        "selected_candidate_id"
    ));
    assert!(remove_required_object_key(
        first_iteration,
        "candidate_evaluations"
    ));

    let Ok(decoded) = serde_json::from_value::<LnsReport>(value) else {
        panic!("expected old report without candidate evaluations to deserialize");
    };

    assert_eq!(decoded.iterations.len(), 1);
    assert_eq!(decoded.iterations[0].selected_candidate_id, None);
    assert_eq!(
        decoded.iterations[0].candidate_evaluations,
        Vec::<constraint_solver_core::RepairCandidateEvaluation>::new()
    );
}

#[test]
fn lns_report_without_probe_step_attempt_index_deserializes_to_zero() {
    let Ok(mut value) = serde_json::to_value(sample_report_with_exploration()) else {
        panic!("expected report to serialize");
    };
    let Some(step) = value
        .get_mut("exploration_phases")
        .and_then(Value::as_array_mut)
        .and_then(|phases| phases.first_mut())
        .and_then(|phase| phase.get_mut("probes"))
        .and_then(Value::as_array_mut)
        .and_then(|probes| probes.first_mut())
        .and_then(|probe| probe.get_mut("steps"))
        .and_then(Value::as_array_mut)
        .and_then(|steps| steps.first_mut())
    else {
        panic!("expected first probe step");
    };
    assert!(remove_required_object_key(step, "attempt_index"));

    let Ok(decoded) = serde_json::from_value::<LnsReport>(value) else {
        panic!("expected old report without probe step attempt index to deserialize");
    };

    assert_eq!(
        decoded.exploration_phases[0].probes[0].steps[0].attempt_index,
        0
    );
}

#[test]
fn structured_exploration_sequence_steps_round_trip_attempt_suffix_identity() {
    let step = LnsExplorationSequenceStepKey::new("op:seeded-attempt#attempt:1", 1);
    let Ok(value) = serde_json::to_value(&step) else {
        panic!("expected sequence step key to serialize");
    };

    assert_eq!(value["identity"], "op:seeded-attempt#attempt:1");
    assert_eq!(value["attempt_index"], serde_json::json!(1_u32));

    let Ok(decoded) = serde_json::from_value::<LnsExplorationSequenceStepKey>(value) else {
        panic!("expected structured sequence step key to deserialize");
    };

    assert_eq!(decoded, step);
}

#[test]
fn lns_report_without_final_state_fields_is_rejected_as_format_break() {
    let Ok(mut value) = serde_json::to_value(sample_report()) else {
        panic!("expected report to serialize");
    };
    assert!(remove_required_object_key(
        &mut value,
        "latest_accepted_score"
    ));
    assert!(remove_required_object_key(&mut value, "returned_score"));
    assert!(remove_required_object_key(&mut value, "final_state"));

    let Err(error) = serde_json::from_value::<LnsReport>(value) else {
        panic!("old report without final-state evidence should not deserialize");
    };

    assert!(
        error.to_string().contains("latest_accepted_score"),
        "missing final-state score should be explicit: {error}"
    );
}

#[test]
fn partial_memory_options_deserialize_missing_fields_as_disabled() {
    let Ok(decoded) = serde_json::from_value::<LnsMemoryOptions>(serde_json::json!({})) else {
        panic!("expected empty memory options to deserialize");
    };

    assert_eq!(decoded, LnsMemoryOptions::disabled());
}

#[test]
fn memory_options_without_initial_tabu_keys_deserializes_empty_seed_list() {
    let key = TabuKey::Move(MoveKey::new("move:seed"));
    let Ok(mut value) = serde_json::to_value(
        LnsMemoryOptions::disabled()
            .with_tabu_tenure(2)
            .with_initial_tabu_key(key),
    ) else {
        panic!("expected memory options to serialize");
    };
    assert!(remove_required_object_key(&mut value, "initial_tabu_keys"));

    let Ok(decoded) = serde_json::from_value::<LnsMemoryOptions>(value) else {
        panic!("expected old memory options without initial tabu keys to deserialize");
    };

    assert_eq!(decoded.tabu_tenure, 2);
    assert_eq!(
        decoded.initial_tabu_keys,
        Vec::<constraint_solver_core::TabuKey>::new()
    );
}
