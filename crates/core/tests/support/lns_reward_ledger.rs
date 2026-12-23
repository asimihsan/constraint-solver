// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared fixtures for ALNS reward-ledger tests.

#![expect(
    clippy::expect_used,
    reason = "test fixtures should fail loudly when invalid"
)]

#[path = "normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

use std::num::NonZeroUsize;

use constraint_solver_core::{
    CpSolveBudget, EntityId, EvaluatedScore, LnsArchiveFeedback, LnsBuiltRepairStatus,
    LnsIterationReport, LnsRepairStatus, Neighborhood, NeighborhoodCandidate,
    NeighborhoodCandidateFeatures, NeighborhoodFeatureBatch, NeighborhoodOutcomeKind,
    NeighborhoodRankingReason, NeighborhoodSamplingDecision, NeighborhoodSizeBucket,
    RankedNeighborhoodCandidate, RecentNeighborhoodOutcomes, RepairAssignmentFingerprint,
    RepairBudgetAllocator, RepairCandidateEvaluation, RepairCandidateId, RepairCapabilities,
    RepairFingerprintStatus, RepairMode, RepairPoolOptions, RepairSource, RepairSubproblem,
    RunMetadata, RunTier, ScoreDelta,
};

const FOCUS: &str = "entity:focus";

/// Builds selector feedback with one repaired sample and one sampled-only sample.
pub fn feedback_with_sampling_decision(
    evaluated_before: EvaluatedScore,
    evaluated_after: EvaluatedScore,
) -> constraint_solver_core::NeighborhoodFeedback {
    let score_delta =
        ScoreDelta::between(&evaluated_before, &evaluated_after).expect("matching schemas");
    let subproblem = RepairSubproblem::new(
        "placement-then-reroute",
        vec![EntityId::from(FOCUS)],
        evaluated_before.clone(),
    );
    constraint_solver_core::NeighborhoodFeedback {
        iteration: 3,
        budget_iterations: 10,
        remaining_iterations: 6,
        neighborhood: Neighborhood::new("placement-then-reroute", vec![EntityId::from(FOCUS)])
            .with_selector_id("sampling-selector")
            .with_sampling_decision(sampling_decision()),
        outcome: NeighborhoodOutcomeKind::NewBest,
        repair_status: LnsRepairStatus::built(&subproblem, LnsBuiltRepairStatus::Repaired),
        pre_repair_score: evaluated_before,
        post_apply_score: Some(evaluated_after.clone()),
        score_delta: Some(score_delta),
        score_delta_error: None,
        best_score: evaluated_after,
        candidate_count: 2,
        selected_candidate_id: Some(RepairCandidateId::from("candidate:selected")),
        representative_candidate_id: Some(RepairCandidateId::from("candidate:selected")),
        archive: LnsArchiveFeedback::default(),
        failure_explanation: None,
    }
}

/// Builds an iteration report that carries a backend estimate and domain score.
pub fn iteration_report_with_backend_estimate(estimate: EvaluatedScore) -> LnsIterationReport {
    let before = normalized_score(5, 5);
    let after = normalized_score(4, 4);
    let subproblem = RepairSubproblem::new(
        "estimate-proof",
        vec![EntityId::from(FOCUS)],
        before.clone(),
    );
    LnsIterationReport {
        schema_version: 1,
        iteration: 2,
        neighborhood: Neighborhood::new("estimate-proof", vec![EntityId::from(FOCUS)])
            .with_selector_id("estimate-selector"),
        backend: "estimate-backend".to_owned(),
        backend_capabilities: RepairCapabilities::default(),
        pre_repair_score: before.clone(),
        repair_status: LnsRepairStatus::built(&subproblem, LnsBuiltRepairStatus::Repaired),
        backend_evidence: Vec::new(),
        failure_explanation: None,
        repair_score_estimate: Some(estimate.score),
        post_apply_score: Some(after.clone()),
        score_delta: Some(ScoreDelta::between(&before, &after).expect("matching schemas")),
        score_delta_error: None,
        memory: None,
        accepted: true,
        acceptance: None,
        selected_candidate_id: Some(RepairCandidateId::from("candidate:representative")),
        representative_candidate_id: Some(RepairCandidateId::from("candidate:representative")),
        candidate_evaluations: Vec::new(),
        best_promotion_origin: None,
        best_improved: false,
        archive_events: Vec::new(),
        best_score: after,
    }
}

/// Builds one candidate-evaluation row for representative-candidate tests.
pub fn candidate_evaluation(
    candidate_id: &'static str,
    repair_pool_rank: u64,
    outcome: constraint_solver_core::MeasuredRepairCandidateOutcome,
) -> RepairCandidateEvaluation {
    RepairCandidateEvaluation {
        proposal_origin: constraint_solver_core::LnsProposalOriginToken {
            outer_iteration: 0,
            execution: constraint_solver_core::LnsDecisionExecutionContext::Ordinary,
            phase_instance_ordinal: None,
            trajectory_ordinal: None,
            step_decision_ordinal: 0,
            proposal_ordinal: repair_pool_rank,
            candidate_id: RepairCandidateId::from(candidate_id),
            assignment_fingerprint: RepairAssignmentFingerprint::from(format!(
                "fingerprint:{candidate_id}"
            )),
            repair_pool_rank,
            neighborhood_candidate_id: "fixture".to_owned(),
            producing_operator_visit: None,
            domain_evidence: Vec::new(),
        },
        candidate_id: RepairCandidateId::from(candidate_id),
        assignment_fingerprint: RepairAssignmentFingerprint::from(format!(
            "fingerprint:{candidate_id}"
        )),
        source: RepairSource::new("test-source"),
        repair_pool_rank,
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
                post_apply_score: normalized_score(9, 9),
                score_delta: Some(
                    ScoreDelta::between(&normalized_score(5, 5), &normalized_score(9, 9))
                        .expect("matching schemas"),
                ),
                score_delta_error: None,
                memory: None,
                acceptance: None,
                outcome,
                selected: false,
                objective_evidence: None,
            },
        ),
    }
}

/// Builds stable run metadata for reward-ledger tests.
pub fn run_metadata() -> RunMetadata {
    RunMetadata::new(
        "lns-reward",
        "ledger",
        "hash:reward-ledger",
        7,
        RunTier::Dev,
    )
}

fn sampling_decision() -> NeighborhoodSamplingDecision {
    let placement = NeighborhoodCandidate::new(
        "sample:placement",
        "placement-then-reroute",
        Neighborhood::new("placement-then-reroute", vec![EntityId::from(FOCUS)]),
    )
    .with_repair_mode(RepairMode::BoundedImprovement)
    .with_repair_budget(CpSolveBudget::assignment_limit(10))
    .with_repair_pool(repair_pool_up_to(4))
    .with_relationship_edge_count(3);
    let route = NeighborhoodCandidate::new(
        "sample:route",
        "route-only",
        Neighborhood::new("route-only", vec![EntityId::from(FOCUS)]),
    )
    .with_size_bucket(NeighborhoodSizeBucket::Small);
    let placement_sampler = constraint_solver_core::SelectorId::from("placement-sampler");
    let route_sampler = constraint_solver_core::SelectorId::from("route-sampler");
    let features = NeighborhoodFeatureBatch::new(vec![
        NeighborhoodCandidateFeatures::from_candidate(
            &placement,
            &placement_sampler,
            RecentNeighborhoodOutcomes::default(),
        ),
        NeighborhoodCandidateFeatures::from_candidate(
            &route,
            &route_sampler,
            RecentNeighborhoodOutcomes::default(),
        ),
    ]);
    let ranked = vec![
        RankedNeighborhoodCandidate {
            sample_id: placement.sample_id.clone(),
            candidate_index: 0,
            score: 20,
            rank: 0,
            reasons: vec![NeighborhoodRankingReason::RelationshipEvidence],
        },
        RankedNeighborhoodCandidate {
            sample_id: route.sample_id.clone(),
            candidate_index: 1,
            score: 1,
            rank: 1,
            reasons: vec![NeighborhoodRankingReason::StableTieBreak],
        },
    ];
    let candidates = [&placement, &route];
    let queue = RepairBudgetAllocator::one_selected().select_queue(&ranked, &candidates);
    NeighborhoodSamplingDecision::new(&features, ranked, &queue)
        .expect("fixture should produce a selected sampling decision")
}

const fn repair_pool_up_to(max_candidate_count: usize) -> RepairPoolOptions {
    let requested = if let Some(value) = NonZeroUsize::new(max_candidate_count) {
        value
    } else {
        NonZeroUsize::MIN
    };
    RepairPoolOptions::up_to(requested)
}
