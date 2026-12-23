// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Conformance laws for the one shared lifecycle transition function.
//!
//! Each law is stated as an invariant over the whole event space, not as an
//! example. Every one has been watched fail with its fix removed.

use super::lifecycle_model::{
    DecisionRecordOrdinal, LifecycleReplay, SearchRunStartedTransition, SearchSource,
    SearchStateAuthority, SearchStateVisitId, SearchStateVisitIdentity,
    SearchableRestoreTransition, TrajectoryInstallationTransition,
};
use crate::{
    LnsDecisionEvent, LnsDecisionExecutionContext, LnsExplorationPhaseKind, LnsStepDecisionEvent,
    LnsStepDecisionIdentity, LnsStepDecisionOutcome, SearchableRestoreKind,
    SearchableRestoreOutcome,
};

const RUN: &str = "lifecycle-replay-law";

fn visit(ordinal: u64) -> SearchStateVisitIdentity {
    SearchStateVisitIdentity {
        run_id: RUN.to_owned(),
        ordinal: SearchStateVisitId(ordinal),
    }
}

fn score(value: i64) -> crate::EvaluatedScore {
    let schema = crate::ScoreSchema::new("lifecycle-replay-law", 1, ["value"]).expect("schema");
    crate::EvaluatedScore {
        score: crate::MultiLevelScore::from_values(schema, [value]).expect("score"),
        status: crate::EvaluationStatus::ModelFeasible,
    }
}

fn run_started(ordinal: u64) -> LnsDecisionEvent {
    LnsDecisionEvent::SearchRunStartedTransition(Box::new(SearchRunStartedTransition {
        record_ordinal: DecisionRecordOrdinal(0),
        visit: visit(ordinal),
        initial_score: score(0),
        initial_fingerprint: None,
    }))
}

fn step_decision(execution: LnsDecisionExecutionContext) -> LnsDecisionEvent {
    LnsDecisionEvent::StepDecision(Box::new(LnsStepDecisionEvent {
        record_ordinal: DecisionRecordOrdinal(0),
        identity: LnsStepDecisionIdentity {
            run_id: RUN.to_owned(),
            outer_iteration: 1,
            execution,
            phase_instance_ordinal: None,
            trajectory_ordinal: None,
            step_decision_ordinal: 0,
        },
        neighborhood: None,
        outcome: LnsStepDecisionOutcome::Ineligible,
    }))
}

fn restore(authority: SearchStateAuthority, result: Option<u64>) -> LnsDecisionEvent {
    LnsDecisionEvent::SearchableRestoreTransition(Box::new(SearchableRestoreTransition {
        record_ordinal: DecisionRecordOrdinal(0),
        attempt_ordinal: 0,
        kind: SearchableRestoreKind::ExplorationRoot,
        authority,
        before_visit: visit(0),
        source_visit: None,
        compensates_attempt_ordinal: None,
        outcome: SearchableRestoreOutcome::Restored,
        result_visit: result.map(visit),
    }))
}

fn installation(result: u64) -> LnsDecisionEvent {
    LnsDecisionEvent::TrajectoryInstallationTransition(Box::new(TrajectoryInstallationTransition {
        record_ordinal: DecisionRecordOrdinal(0),
        trajectory_terminal_source_visit: visit(1),
        before_live_visit: visit(0),
        result_visit: visit(result),
        phase_instance_ordinal: 0,
        trajectory_ordinal: 0,
    }))
}

fn exploration() -> LnsDecisionExecutionContext {
    LnsDecisionExecutionContext::Exploration(LnsExplorationPhaseKind::Restart)
}

fn replay(events: &[LnsDecisionEvent]) -> LifecycleReplay {
    let mut replay = LifecycleReplay::new();
    for event in events {
        replay.apply(event);
    }
    replay
}

/// The law: the execution context a decision is judged against is the one the
/// most recent step decision DECLARED, never a context the consumer assumed.
///
/// This is the whole of the downstream defect: a consumer that never observed
/// `StepDecision` answered every query with the run's initial `Ordinary`
/// context, so once a trajectory opened, its evidence named the live visit
/// while the solver was searching the trajectory.
#[test]
fn the_declared_execution_context_selects_the_decision_source() {
    let ordinary = replay(&[
        run_started(0),
        restore(SearchStateAuthority::TrajectoryLocal, Some(3)),
        step_decision(LnsDecisionExecutionContext::Ordinary),
    ]);
    assert_eq!(
        ordinary.decision_source(),
        Some(&visit(0)),
        "an ordinary decision is taken against the suspended live visit"
    );

    let explored = replay(&[
        run_started(0),
        restore(SearchStateAuthority::TrajectoryLocal, Some(3)),
        step_decision(exploration()),
    ]);
    assert_eq!(
        explored.decision_source(),
        Some(&visit(3)),
        "an exploration decision is taken against the open trajectory"
    );

    // Negative control: with the same trajectory open, the two contexts must
    // NOT agree. If they do, the execution context is being ignored and this
    // law is vacuous.
    assert_ne!(
        ordinary.decision_source(),
        explored.decision_source(),
        "vacuity guard: the execution context must actually change the answer"
    );
}

/// The law: no ending path leaves a trajectory open.
///
/// A trajectory used to be opened in two places and closed in exactly one --
/// installation, which runs only when a probe commits. Every other ending left
/// it open for the rest of the run.
#[test]
fn every_way_a_trajectory_ends_returns_the_search_to_live() {
    let open = [
        run_started(0),
        restore(SearchStateAuthority::TrajectoryLocal, Some(3)),
    ];

    let endings: [(&str, LnsDecisionEvent); 2] = [
        ("installed", installation(4)),
        (
            "abandoned by a live restore",
            restore(SearchStateAuthority::LiveCurrent, Some(5)),
        ),
    ];

    for (name, ending) in endings {
        let mut replay = replay(&open);
        assert!(
            replay
                .source()
                .and_then(super::lifecycle_model::SearchSource::trajectory)
                .is_some(),
            "{name}: the fixture must actually open a trajectory"
        );
        replay.apply(&ending);
        assert!(
            replay
                .source()
                .and_then(super::lifecycle_model::SearchSource::trajectory)
                .is_none(),
            "{name}: the trajectory must be closed"
        );
    }
}

/// The law: closing is total, so any path may call it without checking.
#[test]
fn closing_a_trajectory_that_was_never_opened_is_a_no_op() {
    let before = replay(&[run_started(7)]);
    let after = replay(&[run_started(7), installation(7)]);
    assert_eq!(
        before.decision_source(),
        after.decision_source(),
        "closing with nothing open must not move the source"
    );
}

/// The law: before the run-start anchor there is no source to report, and
/// reporting one would be a fabricated join key.
#[test]
fn an_unanchored_replay_reports_no_source_rather_than_a_plausible_one() {
    let replay = LifecycleReplay::new();
    assert_eq!(replay.decision_source(), None);
    assert_eq!(replay.currently_searched(), None);
    assert_eq!(replay.execution(), LnsDecisionExecutionContext::Ordinary);
}

/// The law: `currently_searched` follows the trajectory regardless of the
/// step's execution context, because predecision and refinement work happens on
/// whatever state is loaded -- distinct from what a DECISION is taken against.
#[test]
fn currently_searched_follows_the_trajectory_even_for_an_ordinary_step() {
    let replay = replay(&[
        run_started(0),
        restore(SearchStateAuthority::TrajectoryLocal, Some(3)),
        step_decision(LnsDecisionExecutionContext::Ordinary),
    ]);
    assert_eq!(replay.currently_searched(), Some(&visit(3)));
    assert_eq!(
        replay.decision_source(),
        Some(&visit(0)),
        "the two questions must have different answers here, or one is redundant"
    );
}

/// The law: the execution and authority rules agree on what an open trajectory
/// means, and disagree only where they are supposed to.
///
/// These two questions used to be answered in three places: `for_execution` on
/// the owning type, and `decision_source` plus `authority_visit` restated in
/// the validator over a live visit and a separate `Option` trajectory.
/// The validator now holds a `SearchSource` and asks it, so the restatements
/// are gone; this pins the relationship they must satisfy.
#[test]
fn the_execution_and_authority_rules_agree_except_where_they_must_differ() {
    let live = visit(0);
    let speculative = visit(1);
    let source = SearchSource::Trajectory {
        visit: speculative.clone(),
        suspended_live: live.clone(),
    };

    // Live authority and ordinary execution both mean the suspended live visit:
    // a trajectory is speculative and is not what ordinary search advances from.
    assert_eq!(
        source.for_authority(SearchStateAuthority::LiveCurrent),
        &live
    );
    assert_eq!(
        source.for_execution(LnsDecisionExecutionContext::Ordinary),
        &live
    );

    // Trajectory authority and exploration execution both mean the trajectory.
    assert_eq!(
        source.for_authority(SearchStateAuthority::TrajectoryLocal),
        &speculative
    );
    assert_eq!(
        source.for_execution(LnsDecisionExecutionContext::Exploration(
            LnsExplorationPhaseKind::Startup
        )),
        &speculative
    );

    // Vacuity guard: the law is only meaningful while the two answers actually
    // differ. With no trajectory open every accessor collapses to one visit, so
    // a rule that ignored its argument would satisfy everything above.
    assert_ne!(live, speculative, "the two states must be distinguishable");
    let plain = SearchSource::Live { visit: live };
    assert_eq!(
        plain.for_authority(SearchStateAuthority::TrajectoryLocal),
        plain.for_execution(LnsDecisionExecutionContext::Ordinary),
        "with no trajectory open the two rules must coincide"
    );
}

/// The law: applying an update by authority is total.
///
/// Advancing live must not silently discard an open trajectory, and opening a
/// trajectory must not disturb the suspended live visit. Callers used to
/// case-split on the arm themselves, which is how a trajectory came to be
/// opened in two places and closed in one.
#[test]
fn applying_an_update_by_authority_preserves_the_other_state() {
    let mut source = SearchSource::Trajectory {
        visit: visit(1),
        suspended_live: visit(0),
    };
    source.apply_authority(SearchStateAuthority::LiveCurrent, visit(2));
    assert_eq!(
        source.trajectory(),
        Some(&visit(1)),
        "advancing live must not discard the open trajectory"
    );
    assert_eq!(source.live(), &visit(2));

    source.apply_authority(SearchStateAuthority::TrajectoryLocal, visit(3));
    assert_eq!(source.trajectory(), Some(&visit(3)));
    assert_eq!(
        source.live(),
        &visit(2),
        "opening a trajectory must not disturb the suspended live visit"
    );
}
