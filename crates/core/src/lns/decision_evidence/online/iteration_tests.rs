// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::lns::decision_evidence::projection::ProposalProjectionInput;
use crate::lns::decision_evidence::proposal_projection::proposal_event;
use crate::{
    EvaluationStatus, LnsDecisionExecutionContext, LnsMemoryReport, LnsProposalDisposition,
    LnsStepDecisionOutcome, MeasuredRepairCandidateEvaluation, MeasuredRepairCandidateOutcome,
    MultiLevelScore, Neighborhood, RepairAssignmentFingerprint, RepairCandidateEvaluation,
    RepairCandidateId, RepairFingerprintStatus, RepairSource, ScoreSchema, TabuKey, TabuReport,
};

#[test]
fn memory_veto_projection_uses_authoritative_best_instead_of_recorder_history() {
    let authoritative_best = score([0, 0]);
    let trajectory_local_best = score([0, 1]);
    let candidate_score = authoritative_best.clone();
    let context = LnsDecisionEvidenceContext::new("run:memory-best", "config:memory-best")
        .expect("valid context");
    let mut recorder = OnlineDecisionRecorder::new(
        context,
        LnsDecisionEvidenceCapacity {
            max_records: 16,
            max_visits: 4,
        },
        crate::LnsEvidencePolicyConfig::default(),
    );
    recorder.start(authoritative_best.clone(), None);
    recorder.previous_best = Some(trajectory_local_best);
    let neighborhood = Neighborhood::new("memory-veto", Vec::new());
    recorder.begin_repaired_step(
        0,
        LnsDecisionExecutionContext::Ordinary,
        None,
        None,
        0,
        &neighborhood,
        None,
        LnsStepDecisionOutcome::ProposalsEvaluated,
    );
    let evaluation = memory_veto_evaluation(candidate_score);
    recorder.observe_trial_rollback(&evaluation.proposal_origin);

    recorder.finalize_proposals(
        &authoritative_best,
        &authoritative_best,
        std::slice::from_ref(&evaluation),
    );
    let proposal = recorder
        .events
        .iter()
        .find_map(|event| match event {
            LnsDecisionEvent::ProposalDecision(proposal) => Some(proposal.as_ref()),
            LnsDecisionEvent::Predecision(_)
            | LnsDecisionEvent::SearchRunStartedTransition(_)
            | LnsDecisionEvent::OperatorVisit(_)
            | LnsDecisionEvent::PreLnsSelectionTransition(_)
            | LnsDecisionEvent::ProposalRefinementLineage(_)
            | LnsDecisionEvent::TrialRollbackTransition(_)
            | LnsDecisionEvent::StepDecision(_)
            | LnsDecisionEvent::AppliedStateTransition(_)
            | LnsDecisionEvent::BestPromotion(_)
            | LnsDecisionEvent::TrajectoryCommit(_)
            | LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | LnsDecisionEvent::ArchiveAction(_)
            | LnsDecisionEvent::SearchableRestoreTransition(_)
            | LnsDecisionEvent::TerminalReturnedStateTransition(_) => None,
        })
        .expect("proposal event");
    assert_eq!(proposal.disposition, LnsProposalDisposition::MemoryVetoed);
    assert_eq!(proposal.best_so_far_before_decision, authoritative_best);
    proposal.validate().expect("valid memory decision");
    let decoded: crate::LnsProposalDecisionEvent =
        serde_json::from_slice(&serde_json::to_vec(proposal).expect("serialize proposal decision"))
            .expect("deserialize proposal decision");
    assert_eq!(decoded.best_so_far_before_decision, authoritative_best);
    decoded.validate().expect("valid decoded memory decision");
}

fn memory_veto_evaluation(candidate_score: EvaluatedScore) -> RepairCandidateEvaluation {
    RepairCandidateEvaluation {
        proposal_origin: crate::LnsProposalOriginToken {
            outer_iteration: 0,
            execution: LnsDecisionExecutionContext::Ordinary,
            phase_instance_ordinal: None,
            trajectory_ordinal: None,
            step_decision_ordinal: 0,
            proposal_ordinal: 0,
            candidate_id: RepairCandidateId::from("candidate:memory"),
            assignment_fingerprint: RepairAssignmentFingerprint::from("assignment:memory"),
            repair_pool_rank: 0,
            neighborhood_candidate_id: "memory-veto".to_owned(),
            producing_operator_visit: None,
            domain_evidence: Vec::new(),
        },
        candidate_id: RepairCandidateId::from("candidate:memory"),
        assignment_fingerprint: RepairAssignmentFingerprint::from("assignment:memory"),
        source: RepairSource::new("source:memory"),
        repair_pool_rank: 0,
        backend_evidence: Vec::new(),
        repair_score_estimate: None,
        ignored_assignment_count: 0,
        scoped_assignment_size: 0,
        fingerprint_status: RepairFingerprintStatus::Missing {
            candidate_present: false,
            current_present: false,
        },
        pre_fingerprint: None,
        evaluation: crate::TrialMeasurement::Evaluated(MeasuredRepairCandidateEvaluation {
            post_fingerprint: None,
            post_apply_score: candidate_score,
            score_delta: None,
            score_delta_error: None,
            memory: Some(LnsMemoryReport {
                pre_fingerprint: None,
                post_fingerprint: None,
                repeat: None,
                tabu: Some(TabuReport {
                    tenure: 2,
                    keys: vec![TabuKey::Entity(crate::EntityId::from("entity:memory"))],
                    hit_keys: vec![TabuKey::Entity(crate::EntityId::from("entity:memory"))],
                    aspiration: false,
                    rejected: true,
                }),
            }),
            acceptance: None,
            outcome: MeasuredRepairCandidateOutcome::RejectedByMemory,
            selected: false,
            objective_evidence: None,
        }),
    }
}

fn score(values: [i64; 2]) -> EvaluatedScore {
    let schema =
        ScoreSchema::new("memory-best-test", 1, ["hard", "soft"]).expect("valid score schema");
    MultiLevelScore::from_values(schema, values)
        .expect("matching score values")
        .evaluated(EvaluationStatus::ModelFeasible)
}

#[test]
fn refused_proposal_projects_only_its_unmeasured_cause_and_rejects_forged_selection() {
    let initial_score = score([0, 1]);
    let mut evaluation = memory_veto_evaluation(initial_score.clone());
    let refusal = crate::DeclaredTrialRefusal::from_cause(
        crate::CandidateSelectionRepairAssemblyError::MissingFrozenCandidate {
            item: crate::EntityId::from("item:outside-domain"),
            candidate: crate::EntityId::from("candidate:unmeasured"),
        },
    )
    .expect("capturable original cause")
    .into_evidence();
    evaluation.evaluation = crate::TrialMeasurement::Refused(refusal.clone());
    let context = LnsDecisionEvidenceContext::new("run:refusal", "config:refusal")
        .expect("valid decision context");
    let proposal = proposal_event(ProposalProjectionInput {
        identity: LnsProposalDecisionIdentity::from_origin(
            context.run_id.clone(),
            &evaluation.proposal_origin,
        ),
        evaluation: &evaluation,
        operator_action: None,
        current_score: &initial_score,
        best_so_far_before_decision: &initial_score,
        context: &context,
    });
    proposal.validate().expect("valid unmeasured proposal");
    assert_eq!(proposal.refusal(), Some(&refusal));
    assert_eq!(
        proposal.disposition,
        LnsProposalDisposition::EvaluationRefused
    );
    assert!(proposal.candidate_score().is_none());
    assert!(proposal.post_fingerprint().is_none());
    assert_eq!(proposal.objective_bindings(), []);
    assert_eq!(proposal.owned_objective_deltas(), []);
    assert!(proposal.memory().is_none());
    assert!(proposal.acceptance().is_none());
    assert!(!proposal.selected);
    assert!(!proposal.accepted_set_member);
    let mut forged_selection = proposal.clone();
    forged_selection.selected = true;
    forged_selection.accepted_set_member = true;
    forged_selection.disposition = LnsProposalDisposition::SelectedApplied;
    assert_eq!(
        forged_selection.validate(),
        Err(
            crate::LnsProposalDecisionValidationError::InvalidDispositionShape {
                disposition: LnsProposalDisposition::SelectedApplied,
                field: crate::LnsProposalDecisionEvidenceField::Measurement,
            }
        )
    );
    let mut forged_score = serde_json::to_value(proposal).expect("serialize proposal");
    forged_score["candidate_score"] = serde_json::to_value(initial_score).expect("serialize score");
    let error = serde_json::from_value::<crate::LnsProposalDecisionEvent>(forged_score)
        .expect_err("a refused proposal cannot carry an outer candidate-score payload");
    assert_eq!(error.classify(), serde_json::error::Category::Data);
    assert!(
        error
            .to_string()
            .starts_with("unknown field `candidate_score`")
    );
}
