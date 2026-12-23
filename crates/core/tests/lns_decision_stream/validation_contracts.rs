// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Malformed decision-stream validation contracts.

use super::*;

#[test]
fn proposal_validator_and_stream_mapping_are_typed_and_precedence_stable() {
    let (mut problem, mut selector, backend, options) = fixture();
    let context = LnsDecisionEvidenceContext::new("run:proposal-validation", "config:validation")
        .expect("context");
    let stream = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        context.clone(),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream");
    let valid = proposals(&stream);
    valid
        .iter()
        .try_for_each(constraint_solver_core::LnsProposalDecisionEvent::validate)
        .expect("valid proposals");

    let mut missing = valid.clone();
    missing[0].effective_config_id.clear();
    assert!(matches!(
        missing[0].validate(),
        Err(
            constraint_solver_core::LnsProposalDecisionValidationError::MissingIdentity {
                field: constraint_solver_core::LnsProposalDecisionIdentityField::EffectiveConfigId
            }
        )
    ));
    assert_eq!(
        canonical_error(&context, &stream, step_events(&stream), missing),
        LnsDecisionStreamError::MissingIdentity
    );

    let mut status = valid.clone();
    status[0]
        .evaluation
        .measured_mut()
        .expect("measured proposal")
        .candidate_score
        .status = constraint_solver_core::EvaluationStatus::ModelInfeasible;
    assert!(matches!(
        status[0].validate(),
        Err(
            constraint_solver_core::LnsProposalDecisionValidationError::ScoreSchemaMismatch {
                role: constraint_solver_core::LnsProposalDecisionScoreRole::Candidate
            }
        )
    ));
    assert!(matches!(
        canonical_error(&context, &stream, step_events(&stream), status),
        LnsDecisionStreamError::InvalidProposalDecision { .. }
    ));

    let mut dangling_and_invalid = valid.clone();
    dangling_and_invalid[0].identity.step.outer_iteration = 99;
    dangling_and_invalid[0].effective_config_id.clear();
    assert_eq!(
        canonical_error(
            &context,
            &stream,
            step_events(&stream),
            dangling_and_invalid,
        ),
        LnsDecisionStreamError::DanglingProposalStep
    );
}

#[test]
fn proposal_validator_rejects_score_disposition_and_nested_mutations() {
    let (mut problem, mut selector, backend, options) = fixture();
    let stream = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:proposal-mutations", "config:mutations")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream");
    let valid = proposals(&stream)[0].clone();

    let mut fingerprint = valid.clone();
    fingerprint.pre_fingerprint = Some(constraint_solver_core::StateFingerprint::from(""));
    assert!(matches!(
        fingerprint.validate(),
        Err(
            constraint_solver_core::LnsProposalDecisionValidationError::MissingIdentity {
                field: constraint_solver_core::LnsProposalDecisionIdentityField::PreFingerprint
            }
        )
    ));

    let mut score_schema = valid.clone();
    let foreign_schema =
        constraint_solver_core::ScoreSchema::new("foreign", 1, ["cost"]).expect("schema");
    score_schema.current_score = constraint_solver_core::MultiLevelScore::from_values(
        foreign_schema,
        [score_schema.current_score.score.values()[0]],
    )
    .expect("score")
    .evaluated(constraint_solver_core::EvaluationStatus::ModelFeasible);
    assert!(matches!(
        score_schema.validate(),
        Err(
            constraint_solver_core::LnsProposalDecisionValidationError::ScoreSchemaMismatch {
                role: constraint_solver_core::LnsProposalDecisionScoreRole::Current
            }
        )
    ));

    let mut disposition = valid.clone();
    disposition
        .evaluation
        .measured_mut()
        .expect("measured proposal")
        .acceptance = None;
    assert!(matches!(
        disposition.validate(),
        Err(
            constraint_solver_core::LnsProposalDecisionValidationError::InvalidDispositionShape {
                field: constraint_solver_core::LnsProposalDecisionEvidenceField::Acceptance,
                ..
            }
        )
    ));

    let mut nested_acceptance = valid;
    nested_acceptance
        .evaluation
        .measured_mut()
        .expect("measured proposal")
        .acceptance
        .as_mut()
        .expect("acceptance")
        .schema_version += 1;
    assert!(matches!(
        nested_acceptance.validate(),
        Err(constraint_solver_core::LnsProposalDecisionValidationError::Acceptance(_))
    ));
}

#[test]
fn proposal_validator_reuses_exact_nested_memory_validation() {
    let mut problem = MultiRepairProblem::new(10)
        .with_fingerprints()
        .with_value_tabu_keys();
    let mut selector = NamedSelector::new(vec!["memory"]);
    let backend = BatchBackend::new(vec![(
        "memory",
        vec![CandidateSpec::new("candidate:memory", 11, 0)],
    )]);
    let options = LnsOptions::synthetic(41, 1)
        .with_tabu_tenure(2)
        .with_initial_tabu_key(value_tabu_key(11));
    let mut proposal = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:memory-mutation", "config:memory-mutation")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream")
    .proposal_decisions()
    .next()
    .expect("proposal")
    .clone();
    proposal
        .evaluation
        .measured_mut()
        .expect("measured proposal")
        .memory
        .as_mut()
        .and_then(|memory| memory.tabu.as_mut())
        .expect("tabu evidence")
        .rejected = false;
    assert!(matches!(
        proposal.validate(),
        Err(constraint_solver_core::LnsProposalDecisionValidationError::Memory(_))
    ));
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one table-like contract covers distinct validation failures"
)]
fn validator_reports_distinct_identity_reference_and_ordinal_failures() {
    let (mut problem, mut selector, backend, options) = fixture();
    let context = LnsDecisionEvidenceContext::new("run:errors", "config:errors").expect("context");
    let stream = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        context.clone(),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream");

    let mut steps = stream.step_decisions().cloned().collect::<Vec<_>>();
    let mut conflict = steps[0].clone();
    conflict.neighborhood = None;
    steps.push(conflict);
    assert_eq!(
        canonical_error(&context, &stream, steps, proposals(&stream)),
        LnsDecisionStreamError::DuplicateConflictingStep
    );

    let mut wrong_context = proposals(&stream);
    "config:other".clone_into(&mut wrong_context[0].effective_config_id);
    assert_eq!(
        LnsDecisionStream::validate_decision_families(
            &context,
            step_events(&stream),
            wrong_context,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .expect_err("context mismatch"),
        LnsDecisionStreamError::ContextIdentityMismatch
    );

    let mut conflicting = proposals(&stream);
    let mut proposal_conflict = conflicting[0].clone();
    proposal_conflict.effective_config_id = "config:conflict".to_owned();
    conflicting.push(proposal_conflict);
    assert_eq!(
        canonical_error(&context, &stream, step_events(&stream), conflicting),
        LnsDecisionStreamError::DuplicateConflictingProposal
    );

    let mut inconsistent = proposals(&stream);
    inconsistent[0].selected = !inconsistent[0].selected;
    assert_eq!(
        LnsDecisionStream::validate_decision_families(
            &context,
            step_events(&stream),
            inconsistent,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
        .expect_err("inconsistent flags"),
        LnsDecisionStreamError::InconsistentProposalDisposition
    );

    let mut gap = proposals(&stream);
    gap[0].identity.proposal_ordinal = 7;
    assert_eq!(
        LnsDecisionStream::validate_decision_families(
            &context,
            step_events(&stream),
            gap,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new()
        )
        .expect_err("gap"),
        LnsDecisionStreamError::OutOfOrderProposalOrdinal
    );

    let mut applied = stream.applied_steps().cloned().collect::<Vec<_>>();
    applied[0].accepted_proposals.reverse();
    assert_eq!(
        LnsDecisionStream::validate_decision_families(
            &context,
            step_events(&stream),
            proposals(&stream),
            applied,
            promotions(&stream),
            commits(&stream),
            archives(&stream)
        )
        .expect_err("order"),
        LnsDecisionStreamError::NoncanonicalAcceptedSet
    );

    let mut dangling = promotions(&stream);
    dangling[0].causing_proposal.proposal_ordinal = 99;
    assert_eq!(
        LnsDecisionStream::validate_decision_families(
            &context,
            step_events(&stream),
            proposals(&stream),
            stream.applied_steps().cloned().collect(),
            dangling,
            commits(&stream),
            archives(&stream)
        )
        .expect_err("dangling"),
        LnsDecisionStreamError::DanglingPromotionProposal
    );
}

#[test]
fn committed_trajectory_rejects_nonzero_start_and_depth_gap() {
    let (context, stream) = exploration_stream();

    let mut steps = step_events(&stream);
    let mut proposal_events = proposals(&stream);
    let mut applied = stream.applied_steps().cloned().collect::<Vec<_>>();
    let mut commit_events = commits(&stream);
    let committed = commit_events[0].speculative_steps[0].clone();
    let nonzero = identity_with_ordinal(&committed, 1);
    replace_step_identity(&mut steps, &committed, &nonzero);
    replace_proposal_step(&mut proposal_events, &committed, &nonzero);
    replace_applied_step(&mut applied, &committed, &nonzero);
    commit_events[0].speculative_steps[0] = nonzero;
    assert_eq!(
        LnsDecisionStream::validate_decision_families(
            &context,
            steps,
            proposal_events,
            applied,
            Vec::new(),
            commit_events,
            Vec::new(),
        )
        .expect_err("nonzero committed start"),
        LnsDecisionStreamError::NoncanonicalTrajectoryCommit
    );

    let mut gap_steps = step_events(&stream);
    let mut gap_proposals = proposals(&stream);
    let mut gap_applied_events = stream.applied_steps().cloned().collect::<Vec<_>>();
    let mut gap_commits = commits(&stream);
    let gap = identity_with_ordinal(&committed, 2);
    let mut gap_step = gap_steps
        .iter()
        .find(|event| event.identity == committed)
        .expect("committed step")
        .clone();
    gap_step.identity = gap.clone();
    gap_steps.push(gap_step);
    for mut gap_proposal in proposals(&stream)
        .into_iter()
        .filter(|proposal| proposal.identity.step == committed)
    {
        gap_proposal.identity.step = gap.clone();
        gap_proposals.push(gap_proposal);
    }
    let mut gap_applied = gap_applied_events
        .iter()
        .find(|event| event.step == committed)
        .expect("committed application")
        .clone();
    gap_applied.step = gap.clone();
    gap_applied.selected_proposal.step = gap.clone();
    for accepted in &mut gap_applied.accepted_proposals {
        accepted.step = gap.clone();
    }
    gap_applied_events.push(gap_applied);
    gap_commits[0].speculative_steps.push(gap);
    assert_eq!(
        LnsDecisionStream::validate_decision_families(
            &context,
            gap_steps,
            gap_proposals,
            gap_applied_events,
            Vec::new(),
            gap_commits,
            Vec::new(),
        )
        .expect_err("committed depth gap"),
        LnsDecisionStreamError::NoncanonicalTrajectoryCommit
    );
}

fn exploration_stream() -> (LnsDecisionEvidenceContext, LnsDecisionStream) {
    let mut problem = MultiRepairProblem::new(10).with_fingerprints();
    let mut selector = NamedSelector::new(vec!["root-a", "root-b"]);
    let backend = BatchBackend::new(vec![
        ("root-a", vec![CandidateSpec::new("candidate:a", 4, 6)]),
        ("root-b", vec![CandidateSpec::new("candidate:b", 5, 5)]),
    ]);
    let context = LnsDecisionEvidenceContext::new("run:commit-errors", "config:commit-errors")
        .expect("context");
    let stream = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(17, 1).with_exploration(
            LnsExplorationConfig::disabled()
                .with_startup_iterations(1)
                .with_operator_repeat_attempts(1)
                .with_max_sequence_depth(1),
        ),
        context.clone(),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream");
    (context, stream)
}

fn identity_with_ordinal(
    identity: &constraint_solver_core::LnsStepDecisionIdentity,
    ordinal: u64,
) -> constraint_solver_core::LnsStepDecisionIdentity {
    let mut updated = identity.clone();
    updated.step_decision_ordinal = ordinal;
    updated
}

fn replace_step_identity(
    events: &mut [constraint_solver_core::LnsStepDecisionEvent],
    old: &constraint_solver_core::LnsStepDecisionIdentity,
    new: &constraint_solver_core::LnsStepDecisionIdentity,
) {
    events
        .iter_mut()
        .filter(|event| event.identity == *old)
        .for_each(|event| {
            event.identity = new.clone();
        });
}

fn replace_proposal_step(
    events: &mut [constraint_solver_core::LnsProposalDecisionEvent],
    old: &constraint_solver_core::LnsStepDecisionIdentity,
    new: &constraint_solver_core::LnsStepDecisionIdentity,
) {
    events
        .iter_mut()
        .filter(|event| event.identity.step == *old)
        .for_each(|event| {
            event.identity.step = new.clone();
        });
}

fn replace_applied_step(
    events: &mut [constraint_solver_core::LnsAppliedStepEvent],
    old: &constraint_solver_core::LnsStepDecisionIdentity,
    new: &constraint_solver_core::LnsStepDecisionIdentity,
) {
    events
        .iter_mut()
        .filter(|event| event.step == *old)
        .for_each(|event| {
            event.step = new.clone();
            event.selected_proposal.step = new.clone();
            for accepted in &mut event.accepted_proposals {
                accepted.step = new.clone();
            }
        });
}

fn step_events(stream: &LnsDecisionStream) -> Vec<constraint_solver_core::LnsStepDecisionEvent> {
    stream.step_decisions().cloned().collect()
}
fn proposals(stream: &LnsDecisionStream) -> Vec<constraint_solver_core::LnsProposalDecisionEvent> {
    stream.proposal_decisions().cloned().collect()
}
fn promotions(stream: &LnsDecisionStream) -> Vec<constraint_solver_core::LnsBestPromotionEvent> {
    stream.best_promotions().cloned().collect()
}
fn commits(stream: &LnsDecisionStream) -> Vec<constraint_solver_core::LnsTrajectoryCommitEvent> {
    stream.trajectory_commits().cloned().collect()
}
fn archives(stream: &LnsDecisionStream) -> Vec<constraint_solver_core::LnsArchiveDecisionEvent> {
    stream.archive_actions().cloned().collect()
}
fn canonical_error(
    context: &LnsDecisionEvidenceContext,
    stream: &LnsDecisionStream,
    steps: Vec<constraint_solver_core::LnsStepDecisionEvent>,
    proposals: Vec<constraint_solver_core::LnsProposalDecisionEvent>,
) -> LnsDecisionStreamError {
    LnsDecisionStream::validate_decision_families(
        context,
        steps,
        proposals,
        stream.applied_steps().cloned().collect(),
        promotions(stream),
        commits(stream),
        archives(stream),
    )
    .expect_err("malformed")
}
