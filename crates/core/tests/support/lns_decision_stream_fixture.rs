// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Cross-target canonical decision-stream fixture.

#![expect(
    clippy::expect_used,
    unreachable_pub,
    reason = "cross-target contract fixtures fail loudly and are imported by sibling test crates"
)]

use constraint_solver_core::{
    LnsArchiveOptions, LnsDecisionEvidenceContext, LnsDecisionStream, LnsExplorationConfig,
    LnsFinalStatePolicy, LnsLifecycleEvent, LnsLifecycleObserver, LnsOptions,
    LnsProposalOriginToken, MultiLevelAcceptancePolicyConfig, ProposalApplicationRole,
    run_lns_with_decision_evidence,
};

use crate::lns_multi_repair_support::{
    BatchBackend, CandidateSpec, MultiRepairProblem, NamedSelector,
};

#[derive(Default)]
struct Observer;

impl LnsLifecycleObserver for Observer {
    fn on_lifecycle_event(&mut self, _event: &LnsLifecycleEvent) {}
}

/// Runs the exact production evidence frontdoor and returns canonical JSON bytes.
pub fn canonical_decision_stream_bytes() -> Vec<u8> {
    let report = production_report();
    serde_json::to_vec(report.decision_stream.as_ref().expect("decision stream"))
        .expect("canonical JSON")
}

/// Runs production exploration, archive, compensation, and terminal paths.
pub fn canonical_lifecycle_matrix_bytes() -> Vec<u8> {
    let streams = [
        exploration_report(false),
        exploration_report(true),
        archive_report(),
        terminal_failure_report(),
    ]
    .map(|report| report.decision_stream.expect("decision stream"));
    serde_json::to_vec(&streams).expect("lifecycle matrix JSON")
}

fn exploration_report(mismatched_install: bool) -> constraint_solver_core::LnsReport {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    if mismatched_install {
        problem = problem.with_restore_offsets(vec![0, 1, 0]);
    }
    let mut selector = NamedSelector::new(vec!["explore"]);
    let backend = BatchBackend::new(vec![(
        "explore",
        vec![CandidateSpec::new("candidate:explore", 4, 6)],
    )]);
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(19, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_max_sequence_depth(1)
                .with_operator_repeat_attempts(1),
        ),
        LnsDecisionEvidenceContext::new(
            if mismatched_install {
                "run:matrix-comp"
            } else {
                "run:matrix-install"
            },
            "config:matrix-exploration",
        )
        .expect("context"),
        &mut Observer,
    )
    .expect("exploration report")
}

fn archive_report() -> constraint_solver_core::LnsReport {
    two_step_report(
        "run:matrix-archive",
        LnsOptions::synthetic(23, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_archive(
                LnsArchiveOptions::elite(4).with_restart_after_non_improving_iterations(1),
            ),
        false,
    )
}

fn terminal_failure_report() -> constraint_solver_core::LnsReport {
    two_step_report(
        "run:matrix-terminal",
        LnsOptions::synthetic(29, 2)
            .with_acceptance(MultiLevelAcceptancePolicyConfig::late(2))
            .with_final_state_policy(LnsFinalStatePolicy::RestoreBestKnown),
        true,
    )
}

fn two_step_report(
    run_id: &str,
    options: LnsOptions,
    reject_restores: bool,
) -> constraint_solver_core::LnsReport {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    if reject_restores {
        problem.restore_error = Some(constraint_solver_core::LnsStateRestoreError::Rejected);
    }
    let mut selector = NamedSelector::new(vec!["best", "late-worse"]);
    let backend = BatchBackend::new(vec![
        ("best", vec![CandidateSpec::new("candidate:best", 5, 0)]),
        (
            "late-worse",
            vec![CandidateSpec::new("candidate:late-worse", 6, 0)],
        ),
    ]);
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new(run_id, "config:matrix").expect("context"),
        &mut Observer,
    )
    .expect("two-step report")
}

/// Returns canonical archive-report bytes from the same production run.
pub fn canonical_archive_report_bytes() -> Vec<u8> {
    serde_json::to_vec(&production_report().archive).expect("archive JSON")
}

/// Returns canonical complete-report bytes from the same production run.
pub fn canonical_lns_report_bytes() -> Vec<u8> {
    serde_json::to_vec(&production_report()).expect("report JSON")
}

fn production_report() -> constraint_solver_core::LnsReport {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["pool"]);
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![
            CandidateSpec::new("candidate:unselected", 5, 0),
            CandidateSpec::new("candidate:selected", 0, 10),
        ],
    )]);
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1),
        LnsDecisionEvidenceContext::new("run:parity", "config:parity").expect("fixture context"),
        &mut Observer,
    )
    .expect("fixture run")
}

fn application_run(
    recorder_enabled: bool,
) -> (
    constraint_solver_core::LnsReport,
    Vec<(ProposalApplicationRole, LnsProposalOriginToken)>,
    i64,
) {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    if recorder_enabled {
        problem = problem.with_application_recorder();
    }
    let mut selector = NamedSelector::new(vec!["pool"]);
    let backend = BatchBackend::new(vec![(
        "pool",
        vec![
            CandidateSpec::new("candidate:unselected", 5, 0),
            CandidateSpec::new("candidate:selected", 0, 10),
        ],
    )]);
    let report = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1),
        LnsDecisionEvidenceContext::new("run:application-parity", "config:application-parity")
            .expect("fixture context"),
        &mut Observer,
    )
    .expect("fixture run");
    (
        report,
        problem.application_callbacks().to_vec(),
        problem.focus,
    )
}

/// Canonical JSON projection of ordered application roles and exact origins.
pub fn canonical_application_callback_bytes() -> Vec<u8> {
    serde_json::to_vec(&application_run(true).1).expect("application callback JSON")
}

/// Proves the fixture-local recorder cannot affect normalized report or returned state.
pub fn application_recorder_is_behavior_inert() -> bool {
    let (enabled_report, enabled_callbacks, enabled_snapshot) = application_run(true);
    let (disabled_report, disabled_callbacks, disabled_snapshot) = application_run(false);
    enabled_report == disabled_report
        && enabled_snapshot == disabled_snapshot
        && !enabled_callbacks.is_empty()
        && disabled_callbacks.is_empty()
}

/// Returns canonical typed context-mismatch error bytes for native/WASM parity.
pub fn context_mismatch_error_bytes() -> Vec<u8> {
    let stream = LnsDecisionStream::from_json(&canonical_decision_stream_bytes()).expect("stream");
    let context = LnsDecisionEvidenceContext::new("run:parity", "config:parity").expect("context");
    let mut proposals = stream.proposal_decisions().cloned().collect::<Vec<_>>();
    "config:mismatch".clone_into(&mut proposals[0].effective_config_id);
    let error = LnsDecisionStream::validate_decision_families(
        &context,
        stream.step_decisions().cloned().collect(),
        proposals,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .expect_err("context mismatch");
    format!("{error:?}").into_bytes()
}

/// Canonical typed missing-origin error bytes.
pub fn missing_origin_error_bytes() -> Vec<u8> {
    let stream = LnsDecisionStream::from_json(&canonical_decision_stream_bytes()).expect("stream");
    let context = LnsDecisionEvidenceContext::new("run:parity", "config:parity").expect("context");
    let mut promotions = stream.best_promotions().cloned().collect::<Vec<_>>();
    promotions[0].causing_proposal.proposal_ordinal = 99;
    canonical_error_bytes(
        &context,
        &stream,
        stream.proposal_decisions().cloned().collect(),
        promotions,
    )
}

/// Canonical typed duplicate-origin error bytes.
pub fn duplicate_origin_error_bytes() -> Vec<u8> {
    let stream = LnsDecisionStream::from_json(&canonical_decision_stream_bytes()).expect("stream");
    let context = LnsDecisionEvidenceContext::new("run:parity", "config:parity").expect("context");
    let mut proposals = stream.proposal_decisions().cloned().collect::<Vec<_>>();
    proposals.push(proposals[0].clone());
    canonical_error_bytes(
        &context,
        &stream,
        proposals,
        stream.best_promotions().cloned().collect(),
    )
}

fn canonical_error_bytes(
    context: &LnsDecisionEvidenceContext,
    stream: &LnsDecisionStream,
    proposals: Vec<constraint_solver_core::LnsProposalDecisionEvent>,
    promotions: Vec<constraint_solver_core::LnsBestPromotionEvent>,
) -> Vec<u8> {
    let error = LnsDecisionStream::validate_decision_families(
        context,
        stream.step_decisions().cloned().collect(),
        proposals,
        stream.applied_steps().cloned().collect(),
        promotions,
        stream.trajectory_commits().cloned().collect(),
        stream.archive_actions().cloned().collect(),
    )
    .expect_err("invalid reference");
    format!("{error:?}").into_bytes()
}
