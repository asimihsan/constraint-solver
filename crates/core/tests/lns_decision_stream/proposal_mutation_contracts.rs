// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exhaustive proposal-local mutation contracts.

use super::*;

use constraint_solver_core::{
    DestroyOperatorKind, EvaluationStatus, LnsOperatorActionValidationError,
    LnsProposalDecisionEvent, LnsProposalDecisionEvidenceField, LnsProposalDecisionIdentityField,
    LnsProposalDecisionScoreRole, LnsProposalDecisionValidationError, MultiLevelScore,
    RepairAssignmentFingerprint, RepairCandidateId, RepairConfigId, RepairOperatorId, ScoreSchema,
    SelectorId, StateFingerprint,
};

#[test]
fn every_required_operator_action_identity_is_rejected_locally() {
    let valid = selected_proposal();
    for (event, source) in [
        (
            {
                let mut value = valid.clone();
                value
                    .operator_action
                    .as_mut()
                    .expect("operator action")
                    .operator_id = " ".into();
                value
            },
            LnsOperatorActionValidationError::EmptyOperatorId,
        ),
        (
            {
                let mut value = valid.clone();
                value
                    .operator_action
                    .as_mut()
                    .expect("operator action")
                    .destroy = DestroyOperatorKind::selector(SelectorId::from(" "));
                value
            },
            LnsOperatorActionValidationError::EmptyDestroyFamilyId,
        ),
        (
            {
                let mut value = valid.clone();
                value
                    .operator_action
                    .as_mut()
                    .expect("operator action")
                    .repair_operator_id = RepairOperatorId::from(" ");
                value
            },
            LnsOperatorActionValidationError::EmptyRepairOperatorId,
        ),
        (
            {
                let mut value = valid.clone();
                value
                    .operator_action
                    .as_mut()
                    .expect("operator action")
                    .repair_config_id = RepairConfigId::from(" ");
                value
            },
            LnsOperatorActionValidationError::EmptyRepairConfigId,
        ),
    ] {
        assert_eq!(
            event.validate(),
            Err(LnsProposalDecisionValidationError::InvalidOperatorAction(
                source
            ))
        );
    }
}

#[test]
fn current_stream_rejects_a_retired_copied_action_identity() {
    let mut value = serde_json::to_value(selected_stream()).expect("stream JSON");
    let proposal = value["events"]
        .as_array_mut()
        .expect("events")
        .iter_mut()
        .find(|event| event.get("event") == Some(&serde_json::json!("proposal-decision")))
        .and_then(|event| event.get_mut("record"))
        .expect("proposal event");
    proposal.as_object_mut().expect("proposal object").insert(
        "canonical_operator_id".to_owned(),
        serde_json::json!("retired:copied-action"),
    );

    let error = LnsDecisionStream::from_json(&serde_json::to_vec(&value).expect("stream bytes"))
        .expect_err("current stream must reject retired copied action identities");
    assert!(matches!(
        error,
        constraint_solver_core::LnsEnvelopeDecodeError::InvalidJson {
            envelope: "lns-decision-stream",
            ..
        }
    ));
}

#[test]
fn current_stream_rejects_retired_nested_action_identity_fields() {
    for field in [
        "producing_operator_action_id",
        "producing_operator_action_config_digest",
    ] {
        let mut value = serde_json::to_value(selected_stream()).expect("stream JSON");
        let identity = value["events"]
            .as_array_mut()
            .expect("events")
            .iter_mut()
            .find(|event| event.get("event") == Some(&serde_json::json!("proposal-decision")))
            .and_then(|event| event.get_mut("record"))
            .and_then(|record| record.get_mut("identity"))
            .and_then(serde_json::Value::as_object_mut)
            .expect("proposal identity");
        identity.insert(field.to_owned(), serde_json::json!("retired:authority"));

        let error =
            LnsDecisionStream::from_json(&serde_json::to_vec(&value).expect("stream bytes"))
                .expect_err("current stream must reject retired nested action identities");
        assert!(matches!(
            error,
            constraint_solver_core::LnsEnvelopeDecodeError::InvalidJson {
                envelope: "lns-decision-stream",
                ..
            }
        ));
    }
}

#[test]
fn current_report_rejects_retired_action_fields_in_origin_tokens() {
    for field in [
        "producing_operator_action_id",
        "producing_operator_action_config_digest",
    ] {
        let mut report = selected_report();
        let origin = report
            .decision_stream
            .as_ref()
            .expect("stream")
            .proposal_decisions()
            .next()
            .expect("proposal")
            .identity
            .origin_token();
        report.best_origin = Some(origin);
        let mut value = serde_json::to_value(report).expect("report JSON");
        constraint_solver_core::LnsReport::from_json(
            &serde_json::to_vec(&value).expect("baseline report bytes"),
        )
        .expect("baseline current report");
        value["best_origin"]
            .as_object_mut()
            .expect("best origin")
            .insert(field.to_owned(), serde_json::json!("retired:authority"));

        let error = constraint_solver_core::LnsReport::from_json(
            &serde_json::to_vec(&value).expect("report bytes"),
        )
        .expect_err("current report must reject retired origin action identities");
        assert!(matches!(
            error,
            constraint_solver_core::LnsEnvelopeDecodeError::InvalidJson {
                envelope: "lns-report",
                ..
            }
        ));
    }
}

#[test]
fn every_required_identity_field_is_rejected_when_empty() {
    let valid = selected_proposal();
    for (event, field) in [
        (
            {
                let mut value = valid.clone();
                value.identity.step.run_id.clear();
                value
            },
            LnsProposalDecisionIdentityField::RunId,
        ),
        (
            {
                let mut value = valid.clone();
                value.effective_config_id.clear();
                value
            },
            LnsProposalDecisionIdentityField::EffectiveConfigId,
        ),
        (
            {
                let mut value = valid.clone();
                value.identity.candidate_id = RepairCandidateId::from("");
                value
            },
            LnsProposalDecisionIdentityField::CandidateId,
        ),
        (
            {
                let mut value = valid.clone();
                value.identity.assignment_fingerprint = RepairAssignmentFingerprint::from("");
                value
            },
            LnsProposalDecisionIdentityField::AssignmentFingerprint,
        ),
        (
            {
                let mut value = valid.clone();
                value.identity.neighborhood_candidate_id.clear();
                value
            },
            LnsProposalDecisionIdentityField::NeighborhoodCandidateId,
        ),
        (
            {
                let mut value = valid.clone();
                value.pre_fingerprint = Some(StateFingerprint::from(""));
                value
            },
            LnsProposalDecisionIdentityField::PreFingerprint,
        ),
        (
            {
                let mut value = valid.clone();
                measured_mut(&mut value).post_fingerprint = Some(StateFingerprint::from(""));
                value
            },
            LnsProposalDecisionIdentityField::PostFingerprint,
        ),
    ] {
        assert_eq!(
            event.validate(),
            Err(LnsProposalDecisionValidationError::MissingIdentity { field })
        );
    }
}

#[test]
fn every_score_role_detects_event_to_acceptance_disagreement() {
    let valid = selected_proposal();
    for (event, role) in [
        (
            {
                let mut value = valid.clone();
                value.current_score = foreign_score(&value.current_score);
                value
            },
            LnsProposalDecisionScoreRole::Current,
        ),
        (
            {
                let mut value = valid.clone();
                let score = foreign_score(value.candidate_score().expect("measured candidate"));
                measured_mut(&mut value).candidate_score = score;
                value
            },
            LnsProposalDecisionScoreRole::Candidate,
        ),
        (
            {
                let mut value = valid.clone();
                value.best_so_far_before_decision =
                    foreign_score(&value.best_so_far_before_decision);
                value
            },
            LnsProposalDecisionScoreRole::Best,
        ),
    ] {
        assert_eq!(
            event.validate(),
            Err(LnsProposalDecisionValidationError::ScoreSchemaMismatch { role })
        );
    }
}

#[test]
fn closed_measurements_and_disposition_evidence_reject_inconsistent_states() {
    let stale = stale_proposal();
    let accepted = selected_proposal();
    let memory = memory_vetoed_proposal();

    let mut missing_pre = stale.clone();
    missing_pre.pre_fingerprint = None;
    assert_disposition_field(
        missing_pre,
        LnsProposalDecisionEvidenceField::PreFingerprint,
    );

    let mut stale_with_measurement = stale;
    stale_with_measurement.evaluation = accepted.evaluation.clone();
    assert_disposition_field(
        stale_with_measurement,
        LnsProposalDecisionEvidenceField::Measurement,
    );

    let mut missing_acceptance = accepted.clone();
    measured_mut(&mut missing_acceptance).acceptance = None;
    assert_disposition_field(
        missing_acceptance,
        LnsProposalDecisionEvidenceField::Acceptance,
    );

    let mut missing_measurement = accepted;
    missing_measurement.evaluation = constraint_solver_core::TrialMeasurement::NotEvaluated;
    assert_disposition_field(
        missing_measurement,
        LnsProposalDecisionEvidenceField::Measurement,
    );

    let mut missing_memory = memory;
    measured_mut(&mut missing_memory).memory = None;
    assert_disposition_field(missing_memory, LnsProposalDecisionEvidenceField::Memory);
}

#[test]
fn nested_acceptance_and_memory_errors_remain_typed() {
    let mut acceptance = selected_proposal();
    measured_mut(&mut acceptance)
        .acceptance
        .as_mut()
        .expect("acceptance")
        .schema_version += 1;
    assert!(matches!(
        acceptance.validate(),
        Err(LnsProposalDecisionValidationError::Acceptance(_))
    ));

    let mut memory = memory_vetoed_proposal();
    measured_mut(&mut memory)
        .memory
        .as_mut()
        .and_then(|report| report.tabu.as_mut())
        .expect("tabu")
        .rejected = false;
    assert!(matches!(
        memory.validate(),
        Err(LnsProposalDecisionValidationError::Memory(_))
    ));
}

#[test]
fn locally_valid_rejected_acceptance_cannot_claim_an_applied_step() {
    let mut event = acceptance_rejected_proposal();
    event.disposition = LnsProposalDisposition::SelectedApplied;
    event.accepted_set_member = true;
    event.selected = true;
    assert_disposition_field(event, LnsProposalDecisionEvidenceField::Acceptance);
}

#[test]
fn candidate_feasibility_has_one_authority_and_rejects_retired_wire_copy() {
    let mut event = selected_proposal();
    assert_eq!(
        event.model_feasibility_status(),
        event.candidate_score().map(|score| score.status)
    );
    measured_mut(&mut event).candidate_score.status = EvaluationStatus::ModelInfeasible;
    assert_eq!(
        event.model_feasibility_status(),
        Some(EvaluationStatus::ModelInfeasible)
    );

    let mut wire = serde_json::to_value(selected_proposal()).expect("proposal JSON");
    wire["model_feasibility_status"] = serde_json::json!("model-infeasible");
    assert!(
        serde_json::from_value::<LnsProposalDecisionEvent>(wire).is_err(),
        "a separately stored feasibility copy is no longer a valid reader state"
    );
}

fn measured_mut(
    event: &mut LnsProposalDecisionEvent,
) -> &mut constraint_solver_core::LnsMeasuredProposalEvaluation {
    event.evaluation.measured_mut().expect("measured fixture")
}

fn foreign_score(
    score: &constraint_solver_core::EvaluatedScore,
) -> constraint_solver_core::EvaluatedScore {
    MultiLevelScore::from_values(
        ScoreSchema::new("foreign-proposal", 1, ["cost"]).expect("schema"),
        [score.score.values()[0]],
    )
    .expect("score")
    .evaluated(EvaluationStatus::ModelFeasible)
}

fn assert_disposition_field(
    event: LnsProposalDecisionEvent,
    field: LnsProposalDecisionEvidenceField,
) {
    let disposition = event.disposition;
    assert_eq!(
        event.validate(),
        Err(LnsProposalDecisionValidationError::InvalidDispositionShape { disposition, field }),
        "mutation must reject the exact disposition evidence field"
    );
}

fn selected_proposal() -> LnsProposalDecisionEvent {
    selected_stream()
        .proposal_decisions()
        .find(|proposal| proposal.disposition == LnsProposalDisposition::SelectedApplied)
        .expect("selected proposal")
        .clone()
}

fn selected_stream() -> LnsDecisionStream {
    selected_report().decision_stream.expect("stream")
}

fn selected_report() -> constraint_solver_core::LnsReport {
    let (mut problem, mut selector, backend, options) = fixture();
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:selected-mutations", "config:mutations")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run")
}

fn stale_proposal() -> LnsProposalDecisionEvent {
    run_single_proposal(
        CandidateSpec::new("candidate:stale", 0, 0).with_fingerprint("focus:other"),
        LnsOptions::synthetic(43, 1),
        "stale",
    )
}

fn memory_vetoed_proposal() -> LnsProposalDecisionEvent {
    run_single_proposal(
        CandidateSpec::new("candidate:memory", 11, 0),
        LnsOptions::synthetic(47, 1)
            .with_tabu_tenure(2)
            .with_initial_tabu_key(value_tabu_key(11)),
        "memory",
    )
}

fn acceptance_rejected_proposal() -> LnsProposalDecisionEvent {
    run_single_proposal(
        CandidateSpec::new("candidate:rejected", 11, 0),
        LnsOptions::synthetic(53, 1),
        "acceptance-rejected",
    )
}

fn run_single_proposal(
    candidate: CandidateSpec,
    options: LnsOptions,
    run: &str,
) -> LnsProposalDecisionEvent {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_value_tabu_keys();
    let mut selector = NamedSelector::new(vec!["case"]);
    let backend = BatchBackend::new(vec![("case", vec![candidate])]);
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new(format!("run:{run}"), "config:mutations").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream")
    .proposal_decisions()
    .next()
    .expect("proposal")
    .clone()
}
