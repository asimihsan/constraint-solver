// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS neighborhood size and destroy-severity policy tests.
#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    DestroySeverity, DestroySeverityPolicy, DifficultyAdjustmentReason, DifficultyDirection,
    EntityId, LnsBuiltRepairStatus, LnsEvidenceKind, LnsFinalStateReport, LnsIterationReport,
    LnsObservabilityOptions, LnsObservabilityRecords, LnsRepairStatus, LnsReport, Neighborhood,
    NeighborhoodDifficultyController, NeighborhoodFeedback, NeighborhoodOutcomeKind,
    NeighborhoodSizePolicy, RepairCapabilities, RepairScopeReport, RepairSubproblem, RunMetadata,
    RunTier, SearchOutcome, StopReason, TargetSolvedRateBand, ViolationKey,
};
#[path = "support/lns_difficulty.rs"]
/// Shared difficulty-policy test fixtures.
pub mod lns_difficulty_support;
use lns_difficulty_support::{
    explained_infeasible_feedback, feedback, feedback_with_remaining, infeasible_explanation,
    score_delta,
};

fn built_status(outcome: LnsBuiltRepairStatus) -> LnsRepairStatus {
    let subproblem = RepairSubproblem::new(
        "difficulty-status",
        vec![EntityId::from("entity:free")],
        normalized_score(0, 0),
    );
    LnsRepairStatus::Built {
        scope: RepairScopeReport::from_subproblem(&subproblem),
        outcome,
    }
}

#[test]
fn difficulty_policy_grows_after_explained_infeasible_rejected_and_stagnant_outcomes() {
    let mut controller = NeighborhoodDifficultyController::robust_default();

    let infeasible = controller.record_feedback(&feedback(
        0,
        NeighborhoodOutcomeKind::Infeasible,
        built_status(LnsBuiltRepairStatus::Infeasible {
            core: vec![ViolationKey::from("core:too-small")],
        }),
        None,
        Some(infeasible_explanation("core:too-small")),
    ));

    assert_eq!(
        infeasible.size.direction,
        DifficultyDirection::Increase,
        "explained infeasible repair should grow the next target size"
    );
    assert_eq!(
        infeasible.size.previous_target_free_entities, 4,
        "decision should preserve the previous target size for debugging"
    );
    assert_eq!(
        infeasible.size.target_free_entities, 6,
        "default growth step should move the next target by two entities"
    );
    assert!(
        infeasible
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::TooSmall),
        "explained infeasible repair should mark the previous scope too small"
    );
    assert_eq!(
        infeasible.severity.severity,
        DestroySeverity::Heavy,
        "growth should increase destroy severity"
    );

    let rejected = controller.record_feedback(&feedback(
        1,
        NeighborhoodOutcomeKind::Rejected,
        built_status(LnsBuiltRepairStatus::Repaired),
        Some(score_delta(0, 2)),
        None,
    ));
    assert!(
        rejected
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::Rejected),
        "rejected repaired candidates should be a growth signal"
    );
    assert!(
        controller
            .current_decision()
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::Rejected),
        "selectors should be able to stamp the latest reasonful decision"
    );

    let stagnant = controller.record_feedback(&feedback(
        2,
        NeighborhoodOutcomeKind::AcceptedNonImprovement,
        built_status(LnsBuiltRepairStatus::Repaired),
        Some(score_delta(0, 0)),
        None,
    ));
    assert_eq!(
        stagnant.repair_budget_bump, 1,
        "long non-improvement streak should deterministically bump repair budget"
    );
    assert!(
        stagnant
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::Stagnant),
        "long non-improvement streak should be recorded as stagnation"
    );
}

#[test]
fn repeated_explained_infeasible_repairs_keep_growing_despite_low_solved_rate() {
    let mut controller = NeighborhoodDifficultyController::robust_default();
    let first = explained_infeasible_feedback(0, "core:first");
    let second = explained_infeasible_feedback(1, "core:second");

    let first_decision = controller.record_feedback(&first);
    let second_decision = controller.record_feedback(&second);

    assert_eq!(first_decision.size.direction, DifficultyDirection::Increase);
    assert_eq!(
        second_decision.size.direction,
        DifficultyDirection::Increase,
        "explained infeasibility means the repair scope is too small, not too hard"
    );
    assert!(
        !second_decision
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::SolvedRateTooLow),
        "low solved-rate shrinkage should be reserved for timeout/no-candidate failures"
    );
}

#[test]
fn bounded_policy_reports_hold_when_growth_is_saturated() {
    let size_policy = NeighborhoodSizePolicy {
        min_entities: 4,
        max_entities: 4,
        initial_entities: 4,
        ..NeighborhoodSizePolicy::robust_default()
    };
    let severity_policy = DestroySeverityPolicy {
        initial_severity: DestroySeverity::Heavy,
        min_severity: DestroySeverity::Light,
        max_severity: DestroySeverity::Heavy,
    };
    let mut controller = NeighborhoodDifficultyController::new(size_policy, severity_policy);

    let decision = controller.record_feedback(&explained_infeasible_feedback(0, "core:bounded"));

    assert_eq!(
        decision.size.direction,
        DifficultyDirection::Hold,
        "size direction should describe actual bounded target movement"
    );
    assert_eq!(
        decision.severity.direction,
        DifficultyDirection::Hold,
        "severity direction should describe actual bounded severity movement"
    );
    assert!(
        decision
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::TooSmall),
        "held-at-bound decisions should still preserve the growth reason"
    );
}

#[test]
fn difficulty_policy_shrinks_after_timeout_destructive_move_and_budget_pressure() {
    let mut controller = NeighborhoodDifficultyController::robust_default();

    let timeout = controller.record_feedback(&feedback(
        0,
        NeighborhoodOutcomeKind::Timeout,
        built_status(LnsBuiltRepairStatus::Timeout),
        None,
        None,
    ));

    assert_eq!(
        timeout.size.direction,
        DifficultyDirection::Decrease,
        "timeout/no-candidate feedback should shrink the next target size"
    );
    assert!(
        timeout
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::TooSlow),
        "timeout should be reported as too slow"
    );

    let destructive = controller.record_feedback(&feedback_with_remaining(
        1,
        1,
        NeighborhoodOutcomeKind::AcceptedNonImprovement,
        built_status(LnsBuiltRepairStatus::Repaired),
        Some(score_delta(0, 9)),
        None,
    ));
    assert_eq!(
        destructive.size.direction,
        DifficultyDirection::Decrease,
        "destructive non-improvement under budget pressure should shrink"
    );
    assert!(
        destructive
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::TooDestructive),
        "worsening accepted move should be reported as too destructive"
    );
    assert!(
        destructive
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::BudgetConstrained),
        "low remaining deterministic budget should be reported"
    );
}

#[test]
fn target_solved_rate_band_grows_when_repairs_are_too_easy() {
    let size_policy = NeighborhoodSizePolicy {
        target_solved_rate: TargetSolvedRateBand::new(100, 200),
        ..NeighborhoodSizePolicy::robust_default()
    };
    let mut controller = NeighborhoodDifficultyController::new(
        size_policy,
        constraint_solver_core::DestroySeverityPolicy::robust_default(),
    );

    let decision = controller.record_feedback(&feedback(
        0,
        NeighborhoodOutcomeKind::AcceptedImprovement,
        built_status(LnsBuiltRepairStatus::Repaired),
        Some(score_delta(-1, 0)),
        None,
    ));

    assert!(
        decision
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::SolvedRateTooHigh),
        "above-band solved rate should be explicit"
    );
    assert_eq!(
        decision.size.direction,
        DifficultyDirection::Increase,
        "too-easy repairs should grow the next neighborhood"
    );
    assert_eq!(
        decision.evidence.solved_rate_per_mille, 1000,
        "solved-rate evidence should be deterministic integer data"
    );
}

#[test]
fn target_solved_rate_band_shrinks_when_repairs_fail_too_often() {
    let size_policy = NeighborhoodSizePolicy {
        target_solved_rate: TargetSolvedRateBand::new(800, 900),
        ..NeighborhoodSizePolicy::robust_default()
    };
    let mut controller = NeighborhoodDifficultyController::new(
        size_policy,
        constraint_solver_core::DestroySeverityPolicy::robust_default(),
    );

    let first = controller.record_feedback(&feedback(
        0,
        NeighborhoodOutcomeKind::Timeout,
        built_status(LnsBuiltRepairStatus::Timeout),
        None,
        None,
    ));
    assert_eq!(first.evidence.solved_rate_per_mille, 0);

    let second = controller.record_feedback(&feedback(
        1,
        NeighborhoodOutcomeKind::Unsupported,
        built_status(LnsBuiltRepairStatus::Unsupported {
            reason: "unsupported synthetic repair".to_owned(),
        }),
        None,
        None,
    ));

    assert_eq!(
        second.size.direction,
        DifficultyDirection::Decrease,
        "below-band solved rate should shrink the next neighborhood"
    );
    assert!(
        second
            .size
            .reasons
            .contains(&DifficultyAdjustmentReason::SolvedRateTooLow),
        "low solved-rate evidence should be explicit"
    );
    assert_eq!(
        second.evidence.timeout_or_no_candidate_rate_per_mille, 1000,
        "timeout/no-candidate rate should be reported as deterministic integer evidence"
    );
}

#[test]
fn difficulty_policy_replays_deterministically_for_same_feedback() {
    let mut first = NeighborhoodDifficultyController::robust_default();
    let mut second = NeighborhoodDifficultyController::robust_default();

    let feedbacks = [
        feedback(
            0,
            NeighborhoodOutcomeKind::Infeasible,
            built_status(LnsBuiltRepairStatus::Infeasible {
                core: vec![ViolationKey::from("core:a")],
            }),
            None,
            Some(infeasible_explanation("core:a")),
        ),
        feedback(
            1,
            NeighborhoodOutcomeKind::Rejected,
            built_status(LnsBuiltRepairStatus::Repaired),
            Some(score_delta(0, 3)),
            None,
        ),
        feedback(
            2,
            NeighborhoodOutcomeKind::Timeout,
            built_status(LnsBuiltRepairStatus::Timeout),
            None,
            None,
        ),
    ];

    let first_decisions: Vec<_> = feedbacks
        .iter()
        .map(|feedback| first.record_feedback(feedback))
        .collect();
    let second_decisions: Vec<_> = feedbacks
        .iter()
        .map(|feedback| second.record_feedback(feedback))
        .collect();

    assert_eq!(
        first_decisions, second_decisions,
        "difficulty policy should be deterministic for identical feedback streams"
    );
}

#[test]
#[expect(
    clippy::panic_in_result_fn,
    reason = "test uses Result for serde plumbing and assertions for semantic report fields"
)]
fn difficulty_decision_round_trips_through_lns_report() -> Result<(), serde_json::Error> {
    let decision = NeighborhoodDifficultyController::robust_default().current_decision();
    let report = LnsReport {
        schema_version: 1,
        fixture: "difficulty-report".to_owned(),
        seed: 7,
        budget_iterations: 1,
        evidence_kind: LnsEvidenceKind::SyntheticFixture,
        seed_score: normalized_score(0, 0),
        latest_accepted_score: normalized_score(0, 0),
        returned_score: normalized_score(0, 0),
        returned_state_origin: constraint_solver_core::LnsReturnedStateOrigin::RunStart,
        best_score: normalized_score(0, 0),
        best_origin: None,
        final_state: LnsFinalStateReport::default(),
        archive: constraint_solver_core::LnsArchiveReport::default(),
        accepted_count: 0,
        rejected_count: 0,
        outcome: SearchOutcome::Unknown,
        stop_reason: StopReason::IterationLimit,
        top_violations: Vec::new(),
        exploration_phases: Vec::new(),
        iterations: vec![LnsIterationReport {
            schema_version: 1,
            iteration: 0,
            neighborhood: Neighborhood::new("difficulty-neighborhood", vec![EntityId::from("e")])
                .with_difficulty_decision(decision.clone()),
            backend: "difficulty-backend".to_owned(),
            backend_capabilities: RepairCapabilities::default(),
            pre_repair_score: normalized_score(0, 0),
            repair_status: built_status(LnsBuiltRepairStatus::Timeout),
            backend_evidence: Vec::new(),
            failure_explanation: None,
            repair_score_estimate: None,
            post_apply_score: None,
            score_delta: None,
            score_delta_error: None,
            memory: None,
            accepted: false,
            acceptance: None,
            selected_candidate_id: None,
            representative_candidate_id: None,
            candidate_evaluations: Vec::new(),
            best_promotion_origin: None,
            best_improved: false,
            archive_events: Vec::new(),
            best_score: normalized_score(0, 0),
        }],
        decision_stream: None,
        pre_lns_selections: Vec::new(),
        pre_lns_resources: None,
        terminal_selector_ineligible_iteration: None,
    };

    let serialized = serde_json::to_value(&report)?;
    let decoded: LnsReport = serde_json::from_value(serialized)?;

    assert_eq!(
        decoded.iterations[0].neighborhood.difficulty_decision,
        Some(decision),
        "LNS reports should preserve typed size/severity evidence"
    );

    let feedback = NeighborhoodFeedback::from_iteration(
        &decoded.iterations[0],
        NeighborhoodOutcomeKind::Timeout,
        decoded.budget_iterations,
    );
    assert_eq!(
        feedback.difficulty_decision().cloned(),
        decoded.iterations[0].neighborhood.difficulty_decision,
        "selector feedback should return the same typed difficulty decision"
    );

    let records = LnsObservabilityRecords::from_report(
        &decoded,
        LnsObservabilityOptions::new(RunMetadata::new(
            "lns-difficulty",
            "round-trip",
            "hash:difficulty",
            7,
            RunTier::Dev,
        )),
    );
    assert_eq!(
        records.iterations[0].difficulty_decision,
        decoded.iterations[0].neighborhood.difficulty_decision,
        "observability rows should preserve size/severity evidence for debugging"
    );
    Ok(())
}
