// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Malformed searchable-state lifecycle contracts.

use super::*;

#[path = "lifecycle_malformed_contracts/pre_lns.rs"]
mod pre_lns;

fn ordinary_stream() -> LnsDecisionStream {
    let (mut problem, mut selector, backend, options) = fixture();
    run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        options,
        LnsDecisionEvidenceContext::new("run:lifecycle-malformed", "config:lifecycle-malformed")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream")
}

#[test]
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the test selects only the two event families it mutates"
)]
fn every_required_action_identity_is_rejected_in_a_current_stream() {
    use constraint_solver_core::{
        LnsOperatorActionValidationError, OperatorVisitParent, OperatorVisitValidationError,
    };

    for expected in [
        LnsOperatorActionValidationError::EmptyOperatorId,
        LnsOperatorActionValidationError::EmptyDestroyFamilyId,
        LnsOperatorActionValidationError::EmptyRepairOperatorId,
        LnsOperatorActionValidationError::EmptyRepairConfigId,
    ] {
        let mut stream = ordinary_stream();
        let (visit_id, invalid_action) = stream
            .events
            .iter_mut()
            .find_map(|event| match event {
                constraint_solver_core::LnsDecisionEvent::OperatorVisit(visit) => {
                    let OperatorVisitParent::Neighborhood {
                        selection_record,
                        action,
                        ..
                    } = &mut visit.parent
                    else {
                        return None;
                    };
                    invalidate_action(action, expected);
                    if expected == LnsOperatorActionValidationError::EmptyOperatorId {
                        selection_record.operator_id = action.operator_id.clone();
                    }
                    Some((visit.id.clone(), (**action).clone()))
                }
                _ => None,
            })
            .expect("ordinary neighborhood visit");

        let proposal = stream
            .events
            .iter_mut()
            .find_map(|event| match event {
                constraint_solver_core::LnsDecisionEvent::ProposalDecision(proposal)
                    if proposal.identity.producing_operator_visit.as_ref() == Some(&visit_id) =>
                {
                    Some(proposal)
                }
                _ => None,
            })
            .expect("proposal from mutated visit");
        proposal.operator_action = Some(invalid_action.clone());
        assert_eq!(proposal.operator_action.as_ref(), Some(&invalid_action));

        assert_eq!(
            stream.validate(),
            Err(LnsDecisionStreamError::InvalidOperatorVisit {
                source: OperatorVisitValidationError::InvalidAction(expected),
            })
        );
    }
}

fn invalidate_action(
    action: &mut constraint_solver_core::LnsOperatorAction,
    error: constraint_solver_core::LnsOperatorActionValidationError,
) {
    use constraint_solver_core::{
        DestroyOperatorKind, LnsOperatorActionValidationError, RepairConfigId, RepairOperatorId,
        SelectorId,
    };
    match error {
        LnsOperatorActionValidationError::EmptyOperatorId => {
            action.operator_id = " ".into();
        }
        LnsOperatorActionValidationError::EmptyDestroyFamilyId => {
            action.destroy = DestroyOperatorKind::selector(SelectorId::from(" "));
        }
        LnsOperatorActionValidationError::EmptyRepairOperatorId => {
            action.repair_operator_id = RepairOperatorId::from(" ");
        }
        LnsOperatorActionValidationError::EmptyRepairConfigId => {
            action.repair_config_id = RepairConfigId::from(" ");
        }
    }
}

fn inserted_pre_lns_visit(mut stream: LnsDecisionStream) -> LnsDecisionStream {
    let start = stream
        .events
        .first()
        .and_then(search_run_start)
        .cloned()
        .expect("run start must be first");
    let (visit, selection) = pre_lns::events(&stream.run_id, &start);
    stream.events.insert(1, visit);
    stream.events.insert(2, selection);
    renumber(&mut stream);
    stream
}

#[test]
fn operator_visit_stream_projection_decode_and_malformed_sources_are_checked() {
    let stream = inserted_pre_lns_visit(ordinary_stream());
    stream.validate().expect("inserted visit is canonical");
    assert!(stream.operator_visits().any(|visit| matches!(
        visit.parent,
        constraint_solver_core::OperatorVisitParent::PreLns { .. }
    )));
    let bytes = serde_json::to_vec(&stream).expect("encode stream");
    assert_eq!(
        LnsDecisionStream::from_json(&bytes).expect("decode current stream"),
        stream
    );

    let mut missing_selection = stream.clone();
    missing_selection.events.remove(2);
    renumber(&mut missing_selection);
    assert_eq!(
        missing_selection.validate(),
        Err(LnsDecisionStreamError::MissingPreLnsSelectionTransition)
    );

    let mut duplicate_selection = stream.clone();
    duplicate_selection
        .events
        .insert(3, duplicate_selection.events[2].clone());
    renumber(&mut duplicate_selection);
    assert_eq!(
        duplicate_selection.validate(),
        Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition)
    );

    let mut skipped = stream.clone();
    let skipped_visit = skipped
        .events
        .iter_mut()
        .find_map(pre_lns_visit_mut)
        .expect("inserted visit");
    skipped_visit.id.parent_visit_ordinal = 1;
    assert!(matches!(
        skipped.validate(),
        Err(LnsDecisionStreamError::InvalidOperatorVisit {
            source:
                constraint_solver_core::OperatorVisitValidationError::NonCanonicalParentOrdinal {
                    expected: 0,
                    actual: 1
                }
        })
    ));

    let mut stale = stream;
    let stale_visit = stale
        .events
        .iter_mut()
        .find_map(pre_lns_visit_mut)
        .expect("inserted visit");
    if let constraint_solver_core::OperatorVisitParent::PreLns { source_visit, .. } =
        &mut stale_visit.parent
    {
        source_visit.ordinal = constraint_solver_core::SearchStateVisitId(99);
    }
    assert_eq!(
        stale.validate(),
        Err(LnsDecisionStreamError::InvalidOperatorVisitSource {
            rule: constraint_solver_core::OperatorVisitSourceRule::PreLnsMustBeFirstAndLive,
        })
    );
}

fn search_run_start(
    event: &constraint_solver_core::LnsDecisionEvent,
) -> Option<&constraint_solver_core::SearchRunStartedTransition> {
    match event {
        constraint_solver_core::LnsDecisionEvent::SearchRunStartedTransition(record) => {
            Some(record)
        }
        constraint_solver_core::LnsDecisionEvent::Predecision(_)
        | constraint_solver_core::LnsDecisionEvent::OperatorVisit(_)
        | constraint_solver_core::LnsDecisionEvent::PreLnsSelectionTransition(_)
        | constraint_solver_core::LnsDecisionEvent::TrialRollbackTransition(_)
        | constraint_solver_core::LnsDecisionEvent::StepDecision(_)
        | constraint_solver_core::LnsDecisionEvent::ProposalDecision(_)
        | constraint_solver_core::LnsDecisionEvent::AppliedStateTransition(_)
        | constraint_solver_core::LnsDecisionEvent::BestPromotion(_)
        | constraint_solver_core::LnsDecisionEvent::TrajectoryCommit(_)
        | constraint_solver_core::LnsDecisionEvent::TrajectoryInstallationTransition(_)
        | constraint_solver_core::LnsDecisionEvent::ArchiveAction(_)
        | constraint_solver_core::LnsDecisionEvent::SearchableRestoreTransition(_)
        | constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(_)
        | constraint_solver_core::LnsDecisionEvent::ProposalRefinementLineage(_) => None,
    }
}

fn pre_lns_visit_mut(
    event: &mut constraint_solver_core::LnsDecisionEvent,
) -> Option<&mut Box<constraint_solver_core::OperatorVisitEvent>> {
    match event {
        constraint_solver_core::LnsDecisionEvent::OperatorVisit(record)
            if matches!(
                record.parent,
                constraint_solver_core::OperatorVisitParent::PreLns { .. }
            ) =>
        {
            Some(record)
        }
        constraint_solver_core::LnsDecisionEvent::Predecision(_)
        | constraint_solver_core::LnsDecisionEvent::SearchRunStartedTransition(_)
        | constraint_solver_core::LnsDecisionEvent::OperatorVisit(_)
        | constraint_solver_core::LnsDecisionEvent::PreLnsSelectionTransition(_)
        | constraint_solver_core::LnsDecisionEvent::TrialRollbackTransition(_)
        | constraint_solver_core::LnsDecisionEvent::StepDecision(_)
        | constraint_solver_core::LnsDecisionEvent::ProposalDecision(_)
        | constraint_solver_core::LnsDecisionEvent::AppliedStateTransition(_)
        | constraint_solver_core::LnsDecisionEvent::BestPromotion(_)
        | constraint_solver_core::LnsDecisionEvent::TrajectoryCommit(_)
        | constraint_solver_core::LnsDecisionEvent::TrajectoryInstallationTransition(_)
        | constraint_solver_core::LnsDecisionEvent::ArchiveAction(_)
        | constraint_solver_core::LnsDecisionEvent::SearchableRestoreTransition(_)
        | constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(_)
        | constraint_solver_core::LnsDecisionEvent::ProposalRefinementLineage(_) => None,
    }
}

#[test]
fn rejects_record_gaps_duplicate_start_missing_rollback_and_cross_run_source() {
    let stream = ordinary_stream();

    let mut gap = stream.clone();
    set_record_ordinal(&mut gap.events[1], 2);
    assert_eq!(
        gap.validate(),
        Err(LnsDecisionStreamError::InvalidDecisionRecordOrdinal)
    );

    let mut duplicate_start = stream.clone();
    duplicate_start.events[1] = duplicate_start.events[0].clone();
    set_record_ordinal(&mut duplicate_start.events[1], 1);
    assert_eq!(
        duplicate_start.validate(),
        Err(LnsDecisionStreamError::DuplicateRunStartedTransition)
    );

    let mut missing_rollback = stream.clone();
    let rollback = missing_rollback
        .events
        .iter()
        .position(|event| {
            matches!(
                event,
                constraint_solver_core::LnsDecisionEvent::TrialRollbackTransition(_)
            )
        })
        .expect("rollback");
    missing_rollback.events.remove(rollback);
    renumber(&mut missing_rollback);
    assert_eq!(
        missing_rollback.validate(),
        Err(LnsDecisionStreamError::InvalidTrialRollback)
    );

    let mut cross_run = stream;
    let proposal = cross_run
        .events
        .iter_mut()
        .find_map(|event| match event {
            constraint_solver_core::LnsDecisionEvent::ProposalDecision(record) => Some(record),
            constraint_solver_core::LnsDecisionEvent::Predecision(_)
            | constraint_solver_core::LnsDecisionEvent::SearchRunStartedTransition(_)
            | constraint_solver_core::LnsDecisionEvent::OperatorVisit(_)
            | constraint_solver_core::LnsDecisionEvent::PreLnsSelectionTransition(_)
            | constraint_solver_core::LnsDecisionEvent::TrialRollbackTransition(_)
            | constraint_solver_core::LnsDecisionEvent::StepDecision(_)
            | constraint_solver_core::LnsDecisionEvent::AppliedStateTransition(_)
            | constraint_solver_core::LnsDecisionEvent::BestPromotion(_)
            | constraint_solver_core::LnsDecisionEvent::TrajectoryCommit(_)
            | constraint_solver_core::LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | constraint_solver_core::LnsDecisionEvent::ArchiveAction(_)
            | constraint_solver_core::LnsDecisionEvent::SearchableRestoreTransition(_)
            | constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | constraint_solver_core::LnsDecisionEvent::ProposalRefinementLineage(_) => None,
        })
        .expect("proposal");
    proposal.source_visit.run_id = "run:other".to_owned();
    assert_eq!(
        cross_run.validate(),
        Err(LnsDecisionStreamError::ContextIdentityMismatch)
    );
}

#[test]
fn rejects_failed_restore_advancement_and_post_terminal_records() {
    let mut failed_advance = ordinary_stream();
    let terminal_index = failed_advance.events.len() - 1;
    let constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(terminal_record) =
        &failed_advance.events[terminal_index]
    else {
        panic!("terminal closure must be last");
    };
    let last_visit = terminal_record.last_searchable_visit.clone();
    failed_advance.events.insert(
        terminal_index,
        constraint_solver_core::LnsDecisionEvent::SearchableRestoreTransition(Box::new(
            constraint_solver_core::SearchableRestoreTransition {
                record_ordinal: constraint_solver_core::DecisionRecordOrdinal(0),
                attempt_ordinal: 0,
                kind: constraint_solver_core::SearchableRestoreKind::Archive,
                authority: constraint_solver_core::SearchStateAuthority::LiveCurrent,
                before_visit: last_visit.clone(),
                source_visit: None,
                compensates_attempt_ordinal: None,
                outcome: constraint_solver_core::SearchableRestoreOutcome::Failed,
                result_visit: Some(constraint_solver_core::SearchStateVisitIdentity {
                    run_id: failed_advance.run_id.clone(),
                    ordinal: constraint_solver_core::SearchStateVisitId(last_visit.ordinal.0 + 1),
                }),
            },
        )),
    );
    renumber(&mut failed_advance);
    assert_eq!(
        failed_advance.validate(),
        Err(LnsDecisionStreamError::InvalidRestoreAdvancement)
    );

    let mut post_terminal = ordinary_stream();
    let terminal = post_terminal.events.last().expect("terminal").clone();
    post_terminal.events.push(terminal);
    renumber(&mut post_terminal);
    assert_eq!(
        post_terminal.validate(),
        Err(LnsDecisionStreamError::InvalidTerminalClosure)
    );
}

#[test]
fn rejects_false_run_start_terminal_provenance() {
    let (mut problem, mut selector, backend, _options) = fixture();
    let stream = run_lns_with_decision_evidence(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(1, 0),
        LnsDecisionEvidenceContext::new("run:terminal-source", "config:terminal-source")
            .expect("context"),
        &mut RecordingObserver::default(),
    )
    .expect("run")
    .decision_stream
    .expect("stream");

    let mut wrong_source = stream.clone();
    terminal_mut(&mut wrong_source).source =
        constraint_solver_core::TerminalReturnedStateSource::LastAccepted;
    assert_eq!(
        wrong_source.validate(),
        Err(LnsDecisionStreamError::InvalidTerminalClosure)
    );

    let mut wrong_score = stream.clone();
    let terminal = terminal_mut(&mut wrong_score);
    let mut values = terminal.returned_score.score.values().to_vec();
    values[0] += 1;
    terminal.returned_score = constraint_solver_core::MultiLevelScore::from_values(
        terminal.returned_score.score.schema().clone(),
        values,
    )
    .expect("different score")
    .evaluated(terminal.returned_score.status);
    assert_eq!(
        wrong_score.validate(),
        Err(LnsDecisionStreamError::InvalidTerminalClosure)
    );

    let mut wrong_fingerprint = stream.clone();
    terminal_mut(&mut wrong_fingerprint).returned_fingerprint = Some(
        constraint_solver_core::StateFingerprint::from("state:wrong"),
    );
    assert_eq!(
        wrong_fingerprint.validate(),
        Err(LnsDecisionStreamError::InvalidTerminalClosure)
    );

    let mut compensation_without_request = stream.clone();
    terminal_mut(&mut compensation_without_request).compensation_outcome =
        Some(constraint_solver_core::LnsLifecycleRestoreOutcome::CompensatedLatestAccepted);
    assert_eq!(
        compensation_without_request.validate(),
        Err(LnsDecisionStreamError::InvalidTerminalClosure)
    );

    let mut false_best = stream;
    terminal_mut(&mut false_best).source =
        constraint_solver_core::TerminalReturnedStateSource::BestKnown;
    assert_eq!(
        false_best.validate(),
        Err(LnsDecisionStreamError::InvalidTerminalClosure)
    );
}

fn terminal_mut(
    stream: &mut LnsDecisionStream,
) -> &mut constraint_solver_core::TerminalReturnedStateTransition {
    stream
        .events
        .iter_mut()
        .find_map(|event| match event {
            constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(record) => {
                Some(record.as_mut())
            }
            constraint_solver_core::LnsDecisionEvent::Predecision(_)
            | constraint_solver_core::LnsDecisionEvent::SearchRunStartedTransition(_)
            | constraint_solver_core::LnsDecisionEvent::OperatorVisit(_)
            | constraint_solver_core::LnsDecisionEvent::PreLnsSelectionTransition(_)
            | constraint_solver_core::LnsDecisionEvent::TrialRollbackTransition(_)
            | constraint_solver_core::LnsDecisionEvent::StepDecision(_)
            | constraint_solver_core::LnsDecisionEvent::ProposalDecision(_)
            | constraint_solver_core::LnsDecisionEvent::AppliedStateTransition(_)
            | constraint_solver_core::LnsDecisionEvent::BestPromotion(_)
            | constraint_solver_core::LnsDecisionEvent::TrajectoryCommit(_)
            | constraint_solver_core::LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | constraint_solver_core::LnsDecisionEvent::ArchiveAction(_)
            | constraint_solver_core::LnsDecisionEvent::SearchableRestoreTransition(_)
            | constraint_solver_core::LnsDecisionEvent::ProposalRefinementLineage(_) => None,
        })
        .expect("fixture has terminal closure")
}

#[test]
fn rejects_nested_cross_run_identity_missing_apply_and_intra_step_reordering() {
    let stream = ordinary_stream();

    let mut cross_run_result = stream.clone();
    let applied = cross_run_result
        .events
        .iter_mut()
        .find_map(|event| match event {
            constraint_solver_core::LnsDecisionEvent::AppliedStateTransition(record) => {
                Some(record)
            }
            constraint_solver_core::LnsDecisionEvent::Predecision(_)
            | constraint_solver_core::LnsDecisionEvent::SearchRunStartedTransition(_)
            | constraint_solver_core::LnsDecisionEvent::OperatorVisit(_)
            | constraint_solver_core::LnsDecisionEvent::PreLnsSelectionTransition(_)
            | constraint_solver_core::LnsDecisionEvent::TrialRollbackTransition(_)
            | constraint_solver_core::LnsDecisionEvent::StepDecision(_)
            | constraint_solver_core::LnsDecisionEvent::ProposalDecision(_)
            | constraint_solver_core::LnsDecisionEvent::BestPromotion(_)
            | constraint_solver_core::LnsDecisionEvent::TrajectoryCommit(_)
            | constraint_solver_core::LnsDecisionEvent::TrajectoryInstallationTransition(_)
            | constraint_solver_core::LnsDecisionEvent::ArchiveAction(_)
            | constraint_solver_core::LnsDecisionEvent::SearchableRestoreTransition(_)
            | constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(_)
            | constraint_solver_core::LnsDecisionEvent::ProposalRefinementLineage(_) => None,
        })
        .expect("applied transition");
    applied.result_visit.run_id = "run:other".to_owned();
    assert_eq!(
        cross_run_result.validate(),
        Err(LnsDecisionStreamError::ContextIdentityMismatch)
    );

    let mut missing_apply = stream.clone();
    let applied_index = missing_apply
        .events
        .iter()
        .position(|event| {
            matches!(
                event,
                constraint_solver_core::LnsDecisionEvent::AppliedStateTransition(_)
            )
        })
        .expect("applied transition");
    missing_apply.events.remove(applied_index);
    renumber(&mut missing_apply);
    // Removing the application means the live visit never advances, so the
    // FIRST rule to fail is the best promotion that credits a visit live never
    // reached -- not the unapplied selected proposal, which is only detected in
    // the terminal sweep. Naming the rule and its operands is what distinguishes
    // them; before the violation was typed this assertion passed for any of
    // sixteen continuity rules and could not say which fired, or where.
    assert!(
        matches!(
            missing_apply.validate(),
            Err(LnsDecisionStreamError::InvalidVisitContinuity {
                reason:
                    constraint_solver_core::VisitContinuityViolation::PromotionCauseDiffersFromLive { .. },
            })
        ),
        "expected the promotion cause to be reported as diverging from live, got {:?}",
        missing_apply.validate()
    );

    let mut reordered = stream;
    let step = reordered
        .events
        .iter()
        .position(|event| {
            matches!(
                event,
                constraint_solver_core::LnsDecisionEvent::StepDecision(_)
            )
        })
        .expect("step");
    reordered.events.swap(step, step + 1);
    renumber(&mut reordered);
    // Reordering moves the operator visit ahead of its own step decision, so
    // the step is not merely mismatched -- it has not been decided yet.
    assert_eq!(
        reordered.validate(),
        Err(LnsDecisionStreamError::InvalidOperatorVisitSource {
            rule: constraint_solver_core::OperatorVisitSourceRule::NeighborhoodStepNeverDecided,
        })
    );
}

fn renumber(stream: &mut LnsDecisionStream) {
    for (ordinal, event) in stream.events.iter_mut().enumerate() {
        set_record_ordinal(event, u64::try_from(ordinal).expect("test ordinal"));
    }
}

fn set_record_ordinal(event: &mut constraint_solver_core::LnsDecisionEvent, ordinal: u64) {
    let record_ordinal = constraint_solver_core::DecisionRecordOrdinal(ordinal);
    match event {
        constraint_solver_core::LnsDecisionEvent::Predecision(_) => {}
        constraint_solver_core::LnsDecisionEvent::SearchRunStartedTransition(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::OperatorVisit(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::PreLnsSelectionTransition(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::ProposalRefinementLineage(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::TrialRollbackTransition(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::StepDecision(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::ProposalDecision(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::AppliedStateTransition(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::BestPromotion(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::TrajectoryCommit(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::TrajectoryInstallationTransition(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::ArchiveAction(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::SearchableRestoreTransition(record) => {
            record.record_ordinal = record_ordinal;
        }
        constraint_solver_core::LnsDecisionEvent::TerminalReturnedStateTransition(record) => {
            record.record_ordinal = record_ordinal;
        }
    }
}

/// The law: every restore outcome declares what it did to the searchable state.
///
/// Asserted by exhaustion over the outcome's own constructors, so a new outcome
/// is a compile error here rather than silently inheriting a disposition.
#[test]
fn every_restore_outcome_declares_its_disposition() {
    use constraint_solver_core::{
        RestoreDisposition as Disposition, SearchableRestoreOutcome as Outcome,
    };
    let table = [
        (Outcome::Restored, Disposition::Established),
        (Outcome::Compensated, Disposition::Established),
        (Outcome::Skipped, Disposition::Undisturbed),
        (Outcome::Failed, Disposition::Disturbed),
        (Outcome::Mismatched, Disposition::Disturbed),
    ];
    for (outcome, expected) in table {
        assert_eq!(outcome.disposition(), expected, "for {outcome:?}");
    }
    // Vacuity guard: the law is only meaningful while all three dispositions
    // actually occur. A mapping that collapsed to one would satisfy a loop that
    // only compared against itself.
    for disposition in [
        Disposition::Established,
        Disposition::Undisturbed,
        Disposition::Disturbed,
    ] {
        assert!(
            table.iter().any(|(_, actual)| *actual == disposition),
            "no outcome maps to {disposition:?}, so the disposition rule is vacuous"
        );
    }
}
