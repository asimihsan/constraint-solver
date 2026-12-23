// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use constraint_solver_core::{
    ConflictCore, CoreCompleteness, CoreMinimality, EntityId, FailureExplanation,
    FailureExplanationSource, LnsArchiveFeedback, LnsBuiltRepairStatus, LnsRepairStatus,
    Neighborhood, NeighborhoodFeedback, NeighborhoodOutcomeKind, ScoreDelta, ViolationKey,
};

#[expect(
    clippy::expect_used,
    reason = "The fixture constructs both values from the same fixed schema."
)]
/// Builds a checked normalized two-level delta for difficulty fixtures.
pub fn score_delta(hard: i64, soft: i64) -> ScoreDelta {
    ScoreDelta::between(&normalized_score(0, 0), &normalized_score(hard, soft))
        .expect("matching schemas")
}

/// Builds representative neighborhood feedback with a default remaining horizon.
pub fn feedback(
    iteration: u64,
    outcome: NeighborhoodOutcomeKind,
    repair_status: LnsRepairStatus,
    score_delta: Option<ScoreDelta>,
    failure_explanation: Option<FailureExplanation>,
) -> NeighborhoodFeedback {
    feedback_with_remaining(
        iteration,
        8,
        outcome,
        repair_status,
        score_delta,
        failure_explanation,
    )
}

/// Builds infeasible feedback with a typed backend conflict explanation.
pub fn explained_infeasible_feedback(iteration: u64, core: &'static str) -> NeighborhoodFeedback {
    feedback(
        iteration,
        NeighborhoodOutcomeKind::Infeasible,
        crate::built_status(LnsBuiltRepairStatus::Infeasible {
            core: vec![ViolationKey::from(core)],
        }),
        None,
        Some(infeasible_explanation(core)),
    )
}

/// Builds a partial backend unsat-core explanation for a fixture constraint.
pub fn infeasible_explanation(core: &'static str) -> FailureExplanation {
    FailureExplanation::new(FailureExplanationSource::BackendUnsatCore).with_core(
        ConflictCore::new(CoreCompleteness::Partial, CoreMinimality::Unknown)
            .with_constraint(ViolationKey::from(core)),
    )
}

/// Builds representative neighborhood feedback with an explicit remaining horizon.
pub fn feedback_with_remaining(
    iteration: u64,
    remaining_iterations: u64,
    outcome: NeighborhoodOutcomeKind,
    repair_status: LnsRepairStatus,
    score_delta: Option<ScoreDelta>,
    failure_explanation: Option<FailureExplanation>,
) -> NeighborhoodFeedback {
    NeighborhoodFeedback {
        iteration,
        budget_iterations: 10,
        remaining_iterations,
        neighborhood: Neighborhood::new("feedback-neighborhood", vec![EntityId::from("e")]),
        outcome,
        repair_status,
        pre_repair_score: normalized_score(1, 1),
        post_apply_score: None,
        score_delta,
        score_delta_error: None,
        best_score: normalized_score(0, 0),
        candidate_count: 0,
        selected_candidate_id: None,
        representative_candidate_id: None,
        archive: LnsArchiveFeedback::default(),
        failure_explanation,
    }
}
