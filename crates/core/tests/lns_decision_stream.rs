// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical LNS proposal-decision and applied-step evidence contracts.

#![expect(
    clippy::expect_used,
    clippy::needless_collect,
    clippy::redundant_clone,
    reason = "contract fixtures fail loudly when static setup or expected errors are absent"
)]

#[path = "support/exact_single_selector.rs"]
pub mod exact_single_selector;

use constraint_solver_core::{
    LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION, LnsAppliedStepDisposition, LnsArchiveOptions,
    LnsDecisionEvidenceContext, LnsDecisionEvidenceContextError, LnsDecisionStream,
    LnsDecisionStreamError, LnsExplorationConfig, LnsLifecycleEvent, LnsLifecycleObserver,
    LnsOptions, LnsProposalDisposition, RepairBatch, RepairBatchBackend, RepairCapabilities,
    RepairSubproblem, ViolationKey, run_lns, run_lns_with_decision_evidence,
};

#[path = "lns_decision_stream/archive_completion_contracts.rs"]
mod archive_completion_contracts;
#[path = "lns_decision_stream/capacity_contracts.rs"]
mod capacity_contracts;
#[path = "lns_decision_stream/capacity_limit_contracts.rs"]
mod capacity_limit_contracts;
#[path = "lns_decision_stream/exact_origin_contracts.rs"]
mod exact_origin_contracts;
#[path = "lns_decision_stream/exploration_edge_contracts.rs"]
mod exploration_edge_contracts;
#[path = "support/exploration_occurrence.rs"]
mod exploration_occurrence;
#[path = "lns_decision_stream/lifecycle_forwarding_contracts.rs"]
mod lifecycle_forwarding_contracts;
#[path = "lns_decision_stream/lifecycle_malformed_contracts.rs"]
mod lifecycle_malformed_contracts;
#[expect(
    dead_code,
    reason = "shared support exposes memory fixtures not used by every test"
)]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "lns_decision_stream/no_proposal_contract.rs"]
mod no_proposal_contract;
#[path = "lns_decision_stream/objective_archive_contracts.rs"]
mod objective_archive_contracts;
#[path = "lns_decision_stream/objective_phase_root_contracts.rs"]
mod objective_phase_root_contracts;
#[path = "lns_decision_stream/objective_proposal_contracts.rs"]
mod objective_proposal_contracts;
#[path = "support/objective_replay.rs"]
mod objective_replay;
#[path = "lns_decision_stream/objective_terminal_contracts.rs"]
mod objective_terminal_contracts;
#[path = "support/lns_decision_stream_fixture.rs"]
mod parity_fixture;
#[path = "lns_decision_stream/proposal_disposition_contracts.rs"]
mod proposal_disposition_contracts;
#[path = "lns_decision_stream/proposal_mutation_contracts.rs"]
mod proposal_mutation_contracts;
#[path = "support/recording_observer.rs"]
mod recording_observer;
#[path = "lns_decision_stream/reward_projection_contracts.rs"]
mod reward_projection_contracts;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;
#[path = "lns_decision_stream/solution_management_contracts.rs"]
mod solution_management_contracts;
#[path = "lns_decision_stream/terminal_contracts.rs"]
mod terminal_contracts;
#[path = "lns_decision_stream/validation_contracts.rs"]
mod validation_contracts;

use lns_multi_repair_support::{
    BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector, value_tabu_key,
};
use recording_observer::RecordingObserver;

#[derive(Default)]
struct CanonicalRecordingObserver {
    events: Vec<constraint_solver_core::LnsDecisionEvent>,
}

impl LnsLifecycleObserver for CanonicalRecordingObserver {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}

    fn on_canonical_decision_event(&mut self, event: &constraint_solver_core::LnsDecisionEvent) {
        self.events.push(event.clone());
    }
}

fn fixture() -> (MultiRepairProblem, NamedSelector, BatchBackend, LnsOptions) {
    (
        MultiRepairProblem::new(10).with_fingerprints(),
        NamedSelector::new(vec!["pool"]),
        BatchBackend::new(vec![(
            "pool",
            vec![
                CandidateSpec::new("candidate:unselected", 5, 0),
                CandidateSpec::new("candidate:selected", 0, 10),
            ],
        )]),
        LnsOptions::synthetic(17, 1),
    )
}

#[test]
fn evidence_frontdoor_records_every_proposal_and_selected_applied_step() {
    let (mut problem, mut selector, backend, options) = fixture();
    let mut observer = CanonicalRecordingObserver::default();
    let context =
        LnsDecisionEvidenceContext::new("run:ordinary", "config:fixture").expect("valid context");
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        context,
        &mut observer,
    )
    .expect("evidence-aware run");
    let stream = report.decision_stream.expect("canonical decision stream");
    assert_eq!(observer.events, stream.events);
    stream.validate().expect("valid searchable-state lifecycle");

    for proposal in stream.proposal_decisions() {
        proposal.validate().expect("valid projected proposal");
    }

    assert_eq!(
        stream.step_decisions().cloned().collect::<Vec<_>>().len(),
        1
    );
    assert_eq!(
        stream
            .proposal_decisions()
            .cloned()
            .collect::<Vec<_>>()
            .len(),
        2
    );
    assert_eq!(stream.applied_steps().cloned().collect::<Vec<_>>().len(), 1);
    assert_eq!(
        stream.proposal_decisions().cloned().collect::<Vec<_>>()[0].disposition,
        LnsProposalDisposition::AcceptedUnselected
    );
    assert_eq!(
        stream.proposal_decisions().cloned().collect::<Vec<_>>()[1].disposition,
        LnsProposalDisposition::SelectedApplied
    );
    assert_eq!(
        stream.applied_steps().cloned().collect::<Vec<_>>()[0]
            .accepted_proposals
            .len(),
        2
    );
}

#[test]
fn deterministic_work_behavior_is_identical_with_decision_evidence() {
    let (mut plain_problem, mut plain_selector, plain_backend, options) = fixture();
    let mut plain = run_lns(
        &mut plain_problem,
        &mut plain_selector,
        &plain_backend,
        options.clone(),
    )
    .expect("plain run");
    let (mut observed_problem, mut observed_selector, observed_backend, _) = fixture();
    let mut observed = run_lns_with_decision_evidence(
        &mut observed_problem,
        &mut observed_selector,
        &observed_backend,
        options,
        LnsDecisionEvidenceContext::new("run:oracle", "config:oracle").expect("valid context"),
        &mut RecordingObserver::default(),
    )
    .expect("observed run");

    observed.decision_stream = None;
    plain.decision_stream = None;
    assert_eq!(behavior_report(&observed), behavior_report(&plain));
    assert_eq!(observed_problem.focus, plain_problem.focus);
    assert_eq!(
        observed_problem.applied_values,
        plain_problem.applied_values
    );
    assert!(plain.iterations.iter().all(|iteration| {
        iteration.candidate_evaluations.iter().all(|evaluation| {
            evaluation
                .proposal_origin
                .producing_operator_visit
                .is_none()
                && evaluation.proposal_origin.domain_evidence.is_empty()
        })
    }));
}

fn behavior_report(report: &constraint_solver_core::LnsReport) -> serde_json::Value {
    fn remove_observational_evidence(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                fields.remove("producing_operator_visit");
                fields.remove("domain_evidence");
                fields.remove("decision_stream");
                fields.values_mut().for_each(remove_observational_evidence);
            }
            serde_json::Value::Array(values) => {
                values.iter_mut().for_each(remove_observational_evidence);
            }
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_) => {}
        }
    }

    let mut value = serde_json::to_value(report).expect("report projection");
    remove_observational_evidence(&mut value);
    value
}

#[test]
fn invalid_context_fails_before_domain_mutation() {
    let (mut problem, mut selector, backend, options) = fixture();
    let error = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext {
            schema_version: LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION,
            run_id: String::new(),
            effective_config_id: "config:fixture".to_owned(),
            objective_observation:
                constraint_solver_core::lns::ObjectiveObservationCapture::Disabled,
        },
        &mut RecordingObserver::default(),
    )
    .expect_err("missing run identity");

    assert_eq!(
        error,
        constraint_solver_core::LnsRunError::DecisionContext(
            LnsDecisionEvidenceContextError::MissingRunId
        )
    );
    assert_eq!(problem.applied_values, Vec::<i64>::new());
}

#[test]
fn detached_family_validator_never_sorts_or_constructs_canonical_storage() {
    let (mut problem, mut selector, backend, options) = fixture();
    let context = LnsDecisionEvidenceContext::new("run:canonical", "config:canonical")
        .expect("valid context");
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        context.clone(),
        &mut RecordingObserver::default(),
    )
    .expect("evidence-aware run");
    let stream = report.decision_stream.expect("stream");
    let mut reversed_proposals = stream
        .proposal_decisions()
        .cloned()
        .collect::<Vec<_>>()
        .clone();
    reversed_proposals.reverse();
    assert!(
        LnsDecisionStream::validate_decision_families(
            &context,
            stream.step_decisions().cloned().collect::<Vec<_>>().clone(),
            reversed_proposals,
            stream.applied_steps().cloned().collect::<Vec<_>>().clone(),
            stream
                .best_promotions()
                .cloned()
                .collect::<Vec<_>>()
                .clone(),
            stream
                .trajectory_commits()
                .cloned()
                .collect::<Vec<_>>()
                .clone(),
            stream
                .archive_actions()
                .cloned()
                .collect::<Vec<_>>()
                .clone(),
        )
        .is_err()
    );

    let duplicate = LnsDecisionStream::validate_decision_families(
        &context,
        vec![
            stream.step_decisions().cloned().collect::<Vec<_>>()[0].clone(),
            stream.step_decisions().cloned().collect::<Vec<_>>()[0].clone(),
        ],
        stream.proposal_decisions().cloned().collect::<Vec<_>>(),
        stream.applied_steps().cloned().collect::<Vec<_>>(),
        stream.best_promotions().cloned().collect::<Vec<_>>(),
        stream.trajectory_commits().cloned().collect::<Vec<_>>(),
        stream.archive_actions().cloned().collect::<Vec<_>>(),
    )
    .expect_err("duplicate step identity");
    assert_eq!(duplicate, LnsDecisionStreamError::DuplicateIdenticalStep);
}

#[test]
fn exploration_retains_full_pool_and_records_speculative_step_then_commit() {
    let (mut problem, mut selector, backend, options) = fixture();
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options.with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(1)
                .with_operator_repeat_attempts(1),
        ),
        LnsDecisionEvidenceContext::new("run:exploration", "config:exploration")
            .expect("valid context"),
        &mut RecordingObserver::default(),
    )
    .expect("exploration evidence run");

    let phase = &report.exploration_phases[0];
    assert_eq!(phase.probes[0].steps[0].candidate_evaluations.len(), 2);
    let stream = report.decision_stream.expect("stream");
    assert_eq!(
        stream
            .proposal_decisions()
            .cloned()
            .collect::<Vec<_>>()
            .len(),
        2
    );
    assert_eq!(stream.applied_steps().cloned().collect::<Vec<_>>().len(), 1);
    assert_eq!(
        stream.applied_steps().cloned().collect::<Vec<_>>()[0].disposition,
        LnsAppliedStepDisposition::SpeculativeTrajectory
    );
    assert_eq!(
        stream
            .trajectory_commits()
            .cloned()
            .collect::<Vec<_>>()
            .len(),
        1
    );
    assert_eq!(
        stream.trajectory_commits().cloned().collect::<Vec<_>>()[0]
            .speculative_steps
            .len(),
        1
    );
}

#[test]
fn exploration_mixed_pool_uses_shared_pre_decision_best_for_stale_sibling() {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["mixed"]);
    let backend = BatchBackend::new(vec![(
        "mixed",
        vec![
            CandidateSpec::new("candidate:stale", 5, 0).with_fingerprint("focus:other"),
            CandidateSpec::new("candidate:selected", 0, 10),
        ],
    )]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(31, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1),
        ),
        LnsDecisionEvidenceContext::new("run:mixed-best", "config:mixed-best").expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("mixed exploration run");
    let phase = report.exploration_phases.first().expect("phase");
    assert_ne!(
        phase.best_so_far_before_phase,
        phase.probes[0].steps[0].best_score
    );
    let proposals = report
        .decision_stream
        .as_ref()
        .expect("stream")
        .proposal_decisions()
        .collect::<Vec<_>>();
    assert_eq!(proposals.len(), 2);
    assert!(proposals.iter().all(|proposal| {
        proposal.best_so_far_before_decision == phase.best_so_far_before_phase
    }));
    assert!(
        proposals
            .iter()
            .any(|proposal| { proposal.disposition == LnsProposalDisposition::Stale })
    );
}

#[test]
fn native_canonical_stream_matches_committed_snapshot() {
    insta::assert_snapshot!(
        "decision_stream",
        snapshot_parity_support::pretty_json(&parity_fixture::canonical_decision_stream_bytes())
    );
}

#[test]
fn native_lifecycle_matrix_matches_committed_snapshot() {
    insta::assert_snapshot!(
        "lifecycle_matrix",
        snapshot_parity_support::pretty_json(&parity_fixture::canonical_lifecycle_matrix_bytes())
    );
}

#[test]
fn native_archive_and_complete_report_match_committed_snapshots() {
    insta::assert_snapshot!(
        "archive_report",
        snapshot_parity_support::pretty_json(&parity_fixture::canonical_archive_report_bytes())
    );
    insta::assert_snapshot!(
        "lns_report",
        snapshot_parity_support::pretty_json(&parity_fixture::canonical_lns_report_bytes())
    );
}

#[test]
fn native_application_callbacks_match_committed_snapshot() {
    insta::assert_snapshot!(
        "application_callbacks",
        snapshot_parity_support::pretty_json(
            &parity_fixture::canonical_application_callback_bytes()
        )
    );
}

#[test]
fn native_context_mismatch_error_bytes_are_typed() {
    assert_eq!(
        parity_fixture::context_mismatch_error_bytes(),
        b"ContextIdentityMismatch"
    );
}

#[test]
fn native_missing_and_duplicate_origin_error_bytes_are_typed() {
    assert_eq!(
        parity_fixture::missing_origin_error_bytes(),
        b"DanglingPromotionProposal"
    );
    assert_eq!(
        parity_fixture::duplicate_origin_error_bytes(),
        b"DuplicateIdenticalProposal"
    );
}

#[test]
fn decision_stream_decoder_rejects_stale_schema() {
    let mut value: serde_json::Value =
        serde_json::from_slice(&parity_fixture::canonical_decision_stream_bytes())
            .expect("stream JSON");
    value["schema_version"] =
        serde_json::json!(constraint_solver_core::LNS_DECISION_STREAM_SCHEMA_VERSION - 1);
    assert_eq!(
        LnsDecisionStream::from_json(&serde_json::to_vec(&value).expect("stale bytes")),
        Err(
            constraint_solver_core::LnsEnvelopeDecodeError::UnsupportedVersion {
                envelope: "lns-decision-stream",
                expected: constraint_solver_core::LNS_DECISION_STREAM_SCHEMA_VERSION,
                actual: constraint_solver_core::LNS_DECISION_STREAM_SCHEMA_VERSION - 1,
            }
        )
    );
}

#[test]
fn objective_trial_refusal_and_selected_replay_preserve_authority() {
    objective_replay::verify();
}
