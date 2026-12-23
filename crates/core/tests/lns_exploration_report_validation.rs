// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Public mutation and decision-matrix coverage for exploration report validation.

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;
#[path = "support/lns_repair_status.rs"]
mod lns_repair_status_fixture;
use lns_repair_status_fixture::built_status;

use constraint_solver_core::{
    EntityId, LnsBuiltRepairStatus, LnsExplorationPhaseDecision, LnsExplorationPhaseKind,
    LnsExplorationPhaseReport, LnsExplorationPhaseValidationError, LnsExplorationProbeOutcome,
    LnsExplorationProbeReport, LnsExplorationProbeStepReport, LnsExplorationSequenceKey,
    LnsExplorationSequenceStepKey, MeasuredRepairCandidateOutcome, Neighborhood,
    RepairCandidateEvaluation, RepairFingerprintStatus, RepairSource, StateFingerprint,
};

fn phase(decision: LnsExplorationPhaseDecision) -> LnsExplorationPhaseReport {
    LnsExplorationPhaseReport {
        phase_instance_ordinal: 0,
        phase_kind: LnsExplorationPhaseKind::Startup,
        iteration: 0,
        root_fingerprint: Some(StateFingerprint::from("root")),
        root_score: normalized_score(0, 0),
        best_so_far_before_phase: normalized_score(0, 0),
        max_sequence_depth: 2,
        operator_repeat_attempts: 2,
        non_singleton_probe_budget: 1,
        probes: Vec::new(),
        selected_probe_index: None,
        decision,
    }
}

fn timeout_phase() -> LnsExplorationPhaseReport {
    let mut report = phase(LnsExplorationPhaseDecision::NoAcceptedProbe);
    report.probes.push(LnsExplorationProbeReport {
        probe_index: 0,
        attempt_index: 0,
        sequence_key: LnsExplorationSequenceKey {
            steps: vec![LnsExplorationSequenceStepKey::new("step", 0)],
        },
        sequence_depth: 1,
        committed: false,
        outcome: LnsExplorationProbeOutcome::Timeout,
        steps: vec![timeout_step()],
        final_score: Some(normalized_score(0, 0)),
        final_fingerprint: Some(StateFingerprint::from("probe")),
    });
    report
}

fn timeout_step() -> LnsExplorationProbeStepReport {
    LnsExplorationProbeStepReport {
        step_index: 0,
        attempt_index: 0,
        neighborhood: Neighborhood::new("step", vec![EntityId::from("entity:x")]),
        pre_repair_score: normalized_score(0, 0),
        repair_status: built_status(LnsBuiltRepairStatus::Timeout),
        accepted: false,
        acceptance: None,
        memory: None,
        candidate_count: 0,
        candidate_evaluations: Vec::new(),
        best_promotion_origin: None,
        best_improved: false,
        selected_candidate_id: None,
        representative_candidate_id: None,
        post_apply_score: None,
        score_delta: None,
        best_score: normalized_score(0, 0),
    }
}

fn accepted_phase(outcome: LnsExplorationProbeOutcome) -> LnsExplorationPhaseReport {
    let mut report = phase(LnsExplorationPhaseDecision::RestoreFailed);
    let candidate = candidate("candidate", 0);
    let mut step = timeout_step();
    step.repair_status = built_status(LnsBuiltRepairStatus::Repaired);
    step.accepted = true;
    step.candidate_count = 1;
    step.selected_candidate_id = Some(candidate.candidate_id.clone());
    step.representative_candidate_id = Some(candidate.candidate_id.clone());
    step.candidate_evaluations = vec![candidate];
    report.probes.push(LnsExplorationProbeReport {
        probe_index: 0,
        attempt_index: 0,
        sequence_key: LnsExplorationSequenceKey {
            steps: vec![LnsExplorationSequenceStepKey::new("step", 0)],
        },
        sequence_depth: 1,
        committed: outcome == LnsExplorationProbeOutcome::Committed,
        outcome,
        steps: vec![step],
        final_score: Some(normalized_score(0, 0)),
        final_fingerprint: Some(StateFingerprint::from("probe")),
    });
    report.selected_probe_index = (outcome == LnsExplorationProbeOutcome::Committed).then_some(0);
    report.decision = if outcome == LnsExplorationProbeOutcome::Committed {
        LnsExplorationPhaseDecision::CommittedProbe
    } else {
        LnsExplorationPhaseDecision::RestoreFailed
    };
    report
}

fn candidate(id: &str, rank: u64) -> RepairCandidateEvaluation {
    let candidate_id = constraint_solver_core::RepairCandidateId::from(id);
    let assignment_fingerprint =
        constraint_solver_core::RepairAssignmentFingerprint::from(format!("assignment:{id}"));
    RepairCandidateEvaluation {
        proposal_origin: constraint_solver_core::LnsProposalOriginToken {
            outer_iteration: 0,
            execution: constraint_solver_core::LnsDecisionExecutionContext::Exploration(
                LnsExplorationPhaseKind::Startup,
            ),
            phase_instance_ordinal: Some(0),
            trajectory_ordinal: None,
            step_decision_ordinal: 0,
            proposal_ordinal: rank,
            candidate_id: candidate_id.clone(),
            assignment_fingerprint: assignment_fingerprint.clone(),
            repair_pool_rank: rank,
            neighborhood_candidate_id: "fixture".to_owned(),
            producing_operator_visit: None,
            domain_evidence: Vec::new(),
        },
        candidate_id,
        assignment_fingerprint,
        source: RepairSource::new("fixture"),
        repair_pool_rank: rank,
        backend_evidence: Vec::new(),
        repair_score_estimate: None,
        ignored_assignment_count: 0,
        scoped_assignment_size: 1,
        fingerprint_status: RepairFingerprintStatus::Missing {
            candidate_present: false,
            current_present: false,
        },
        pre_fingerprint: None,
        evaluation: constraint_solver_core::TrialMeasurement::Evaluated(
            constraint_solver_core::MeasuredRepairCandidateEvaluation {
                post_fingerprint: None,
                post_apply_score: normalized_score(0, 0),
                score_delta: None,
                score_delta_error: None,
                memory: None,
                acceptance: None,
                outcome: MeasuredRepairCandidateOutcome::Viable,
                selected: true,
                objective_evidence: None,
            },
        ),
    }
}

#[test]
fn every_decision_has_the_expected_empty_or_probe_shape() {
    for decision in [
        LnsExplorationPhaseDecision::UnsupportedSelector,
        LnsExplorationPhaseDecision::SnapshotUnavailable,
        LnsExplorationPhaseDecision::FingerprintUnavailable,
        LnsExplorationPhaseDecision::NoEligibleProbes,
    ] {
        phase(decision).validate().expect("decision forbids probes");
    }
    phase(LnsExplorationPhaseDecision::RestoreFailed)
        .validate()
        .expect("restore can fail before probing");
    assert!(matches!(
        phase(LnsExplorationPhaseDecision::CommittedProbe).validate(),
        Err(LnsExplorationPhaseValidationError::EmptyProbes(_))
    ));
    assert!(matches!(
        phase(LnsExplorationPhaseDecision::NoAcceptedProbe).validate(),
        Err(LnsExplorationPhaseValidationError::EmptyProbes(_))
    ));
}

#[test]
fn legal_terminal_shapes_validate_including_restore_prefix_and_no_continuation() {
    timeout_phase().validate().expect("no-accepted probe");
    accepted_phase(LnsExplorationProbeOutcome::Committed)
        .validate()
        .expect("committed probe");
    accepted_phase(LnsExplorationProbeOutcome::Accepted)
        .validate()
        .expect("restore failure after accepted prefix");
    accepted_phase(LnsExplorationProbeOutcome::NoContinuation)
        .validate()
        .expect("no-continuation retains accepted prefix");
}

#[test]
#[expect(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "the mutation matrix intentionally exercises independent validation families"
)]
fn mutation_errors_cover_indices_attempts_candidates_and_terminal_decisions() {
    let mut probe_index = timeout_phase();
    probe_index.probes[0].probe_index = 1;
    assert!(matches!(
        probe_index.validate(),
        Err(LnsExplorationPhaseValidationError::ProbeIndexOrder(_))
    ));

    let mut step_index = timeout_phase();
    step_index.probes[0].steps[0].step_index = 1;
    assert!(matches!(
        step_index.validate(),
        Err(LnsExplorationPhaseValidationError::StepIndexOrder(_))
    ));

    let mut sequence_shape = timeout_phase();
    sequence_shape.probes[0].sequence_depth = 2;
    assert!(matches!(
        sequence_shape.validate(),
        Err(LnsExplorationPhaseValidationError::SequenceShape(_))
    ));

    let mut attempt_range = timeout_phase();
    attempt_range.operator_repeat_attempts = 1;
    attempt_range.probes[0].steps[0].attempt_index = 1;
    attempt_range.probes[0].sequence_key.steps[0].attempt_index = 1;
    attempt_range.probes[0].attempt_index = 1;
    assert!(matches!(
        attempt_range.validate(),
        Err(LnsExplorationPhaseValidationError::AttemptOutOfRange(_))
    ));

    let mut terminal_attempt = timeout_phase();
    terminal_attempt.probes[0].attempt_index = 1;
    assert!(matches!(
        terminal_attempt.validate(),
        Err(LnsExplorationPhaseValidationError::TerminalAttemptMismatch(
            _
        ))
    ));

    let mut candidate_count = accepted_phase(LnsExplorationProbeOutcome::Committed);
    candidate_count.probes[0].steps[0].candidate_count = 0;
    assert!(matches!(
        candidate_count.validate(),
        Err(LnsExplorationPhaseValidationError::CandidateCountMismatch(
            _
        ))
    ));

    let mut repaired_without_candidates = timeout_phase();
    repaired_without_candidates.probes[0].steps[0].repair_status =
        built_status(LnsBuiltRepairStatus::Repaired);
    assert!(matches!(
        repaired_without_candidates.validate(),
        Err(LnsExplorationPhaseValidationError::RepairStatusCandidateMismatch(_))
    ));

    let mut failed_with_candidates = accepted_phase(LnsExplorationProbeOutcome::Committed);
    failed_with_candidates.probes[0].steps[0].repair_status =
        built_status(LnsBuiltRepairStatus::Timeout);
    assert!(matches!(
        failed_with_candidates.validate(),
        Err(LnsExplorationPhaseValidationError::RepairStatusCandidateMismatch(_))
    ));

    let mut origin_identity = accepted_phase(LnsExplorationProbeOutcome::Committed);
    origin_identity.probes[0].steps[0].candidate_evaluations[0]
        .proposal_origin
        .candidate_id = constraint_solver_core::RepairCandidateId::from("other");
    assert!(matches!(
        origin_identity.validate(),
        Err(LnsExplorationPhaseValidationError::CandidateOriginIdentityMismatch(_))
    ));

    let mut candidate_rank = accepted_phase(LnsExplorationProbeOutcome::Committed);
    candidate_rank.probes[0].steps[0].candidate_evaluations[0].repair_pool_rank = 1;
    candidate_rank.probes[0].steps[0].candidate_evaluations[0]
        .proposal_origin
        .repair_pool_rank = 1;
    assert!(matches!(
        candidate_rank.validate(),
        Err(LnsExplorationPhaseValidationError::CandidateRankOrder(_))
    ));

    let mut representative = accepted_phase(LnsExplorationProbeOutcome::Committed);
    representative.probes[0].steps[0].representative_candidate_id =
        Some(constraint_solver_core::RepairCandidateId::from("missing"));
    assert!(matches!(
        representative.validate(),
        Err(LnsExplorationPhaseValidationError::RepresentativeCandidateMissing(_))
    ));

    let mut selection = accepted_phase(LnsExplorationProbeOutcome::Committed);
    selection.probes[0].steps[0].accepted = false;
    assert!(matches!(
        selection.validate(),
        Err(LnsExplorationPhaseValidationError::CandidateSelectionMismatch(_))
    ));

    let mut selected_representative = accepted_phase(LnsExplorationProbeOutcome::Committed);
    selected_representative.probes[0].steps[0].representative_candidate_id = None;
    assert!(matches!(
        selected_representative.validate(),
        Err(LnsExplorationPhaseValidationError::SelectedRepresentativeMismatch(_))
    ));

    let mut stale = accepted_phase(LnsExplorationProbeOutcome::Committed);
    stale.probes[0].steps[0].candidate_evaluations[0].fingerprint_status =
        RepairFingerprintStatus::Stale {
            candidate: StateFingerprint::from("old"),
            current: StateFingerprint::from("new"),
        };
    assert!(matches!(
        stale.validate(),
        Err(LnsExplorationPhaseValidationError::SelectedCandidateNotViable(_))
    ));

    let mut duplicate_id = accepted_phase(LnsExplorationProbeOutcome::Committed);
    let duplicate = candidate("candidate", 1);
    duplicate_id.probes[0].steps[0]
        .candidate_evaluations
        .push(duplicate);
    duplicate_id.probes[0].steps[0].candidate_evaluations[1]
        .evaluation
        .measured_mut()
        .expect("measured fixture")
        .selected = false;
    duplicate_id.probes[0].steps[0].candidate_count = 2;
    assert!(matches!(
        duplicate_id.validate(),
        Err(LnsExplorationPhaseValidationError::DuplicateCandidateId(_))
    ));

    let mut duplicate_fingerprint = accepted_phase(LnsExplorationProbeOutcome::Committed);
    let mut duplicate_fingerprint_candidate = candidate("other", 1);
    duplicate_fingerprint_candidate.assignment_fingerprint =
        duplicate_fingerprint.probes[0].steps[0].candidate_evaluations[0]
            .assignment_fingerprint
            .clone();
    duplicate_fingerprint_candidate
        .proposal_origin
        .assignment_fingerprint = duplicate_fingerprint_candidate
        .assignment_fingerprint
        .clone();
    duplicate_fingerprint_candidate
        .evaluation
        .measured_mut()
        .expect("measured fixture")
        .selected = false;
    duplicate_fingerprint.probes[0].steps[0]
        .candidate_evaluations
        .push(duplicate_fingerprint_candidate);
    duplicate_fingerprint.probes[0].steps[0].candidate_count = 2;
    assert!(matches!(
        duplicate_fingerprint.validate(),
        Err(LnsExplorationPhaseValidationError::DuplicateAssignmentFingerprint(_))
    ));

    let mut outcome = timeout_phase();
    outcome.probes[0].outcome = LnsExplorationProbeOutcome::Rejected;
    assert!(matches!(
        outcome.validate(),
        Err(LnsExplorationPhaseValidationError::OutcomeMismatch(_))
    ));

    let mut committed_flag = timeout_phase();
    committed_flag.probes[0].committed = true;
    assert!(matches!(
        committed_flag.validate(),
        Err(LnsExplorationPhaseValidationError::CommittedProbeMismatch(
            _
        ))
    ));

    let mut terminal_acceptance = accepted_phase(LnsExplorationProbeOutcome::NoContinuation);
    terminal_acceptance.probes[0].steps[0].accepted = false;
    terminal_acceptance.probes[0].steps[0].selected_candidate_id = None;
    terminal_acceptance.probes[0].steps[0].candidate_evaluations[0]
        .evaluation
        .measured_mut()
        .expect("measured fixture")
        .selected = false;
    assert!(matches!(
        terminal_acceptance.validate(),
        Err(LnsExplorationPhaseValidationError::TerminalAcceptanceMismatch(_))
    ));

    let mut decision = accepted_phase(LnsExplorationProbeOutcome::Accepted);
    decision.decision = LnsExplorationPhaseDecision::NoAcceptedProbe;
    assert!(matches!(
        decision.validate(),
        Err(LnsExplorationPhaseValidationError::DecisionMismatch(_))
    ));

    let mut unexpected = phase(LnsExplorationPhaseDecision::UnsupportedSelector);
    unexpected.probes = timeout_phase().probes;
    assert!(matches!(
        unexpected.validate(),
        Err(LnsExplorationPhaseValidationError::UnexpectedProbes(_))
    ));

    let mut selected_range = timeout_phase();
    selected_range.selected_probe_index = Some(1);
    assert!(matches!(
        selected_range.validate(),
        Err(LnsExplorationPhaseValidationError::SelectedProbeOutOfRange(
            _
        ))
    ));
}

#[path = "lns_exploration_report_validation/portable_cause.rs"]
mod portable_cause;
