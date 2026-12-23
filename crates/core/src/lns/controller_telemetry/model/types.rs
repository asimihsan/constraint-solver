// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Plain data records used by controller observations.

use std::{error, fmt};

use serde::{Deserialize, Serialize};

use crate::{
    ControllerActionSetFingerprint, EvaluatedScore, LnsOperatorId, OperatorRewardEventId,
    RepairCandidateEvaluation, RepairConfigId, RepairMode, RepairOperatorId, RepairPoolOptions,
    RngEvidence, SelectorId,
    ids::push_len_prefixed_identity_part,
    lns::{
        DestroySeverity, LnsIterationReport, LnsOperatorAction, LnsRepairStatus, LnsReport,
        NeighborhoodDifficultyDecision, NeighborhoodSizeBucket, OperatorEligibility,
        OperatorRewardEvent, OperatorRewardJoinKeys, OperatorRewardReaction,
        OperatorSegmentEvidence, OperatorSelectionDebugMode, OperatorSelectionEvidence,
        OperatorSelectionPolicyKind, RewardClass, RewardEffort, RewardPoints, RewardRate,
        ScoreDelta,
    },
    observability::{CheckerStatus, ObservabilityMissingReason, ObservedValue},
};

/// Current feature schema for controller-ready observations.
///
/// Increment this when field meanings change in a way that offline datasets or
/// controller adapters must handle explicitly.
pub const CONTROLLER_FEATURE_SCHEMA_VERSION: u32 = 4;

/// Deterministic effort fields visible to future controller datasets.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ControllerEffort {
    /// Reward-normalization effort supplied by the caller or reward ledger.
    pub reward: RewardEffort,
    /// Backend deterministic effort if exposed by the harness.
    pub backend_deterministic_effort: ObservedValue<u64>,
    /// Propagation count if exposed by the backend or harness.
    pub propagations: ObservedValue<u64>,
}

impl ControllerEffort {
    /// Creates effort evidence where backend counters are explicitly absent.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            reward: RewardEffort::from_candidate_count(0),
            backend_deterministic_effort: ObservedValue::unavailable(
                ObservabilityMissingReason::BackendDidNotReport,
            ),
            propagations: ObservedValue::unavailable(
                ObservabilityMissingReason::BackendDidNotReport,
            ),
        }
    }
}

/// Error returned when an LNS report cannot provide the requested observation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ControllerObservationError {
    /// The requested iteration index is outside the retained report.
    IterationIndexOutOfBounds {
        /// Requested zero-based iteration index.
        index: usize,
        /// Number of retained iterations in the report.
        iteration_count: usize,
    },
}

impl fmt::Display for ControllerObservationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IterationIndexOutOfBounds {
                index,
                iteration_count,
            } => write!(
                f,
                "controller observation iteration index {index} is out of bounds for {iteration_count} retained iterations"
            ),
        }
    }
}

impl error::Error for ControllerObservationError {}

/// Metadata naming the policy family that produced an observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ControllerPolicyIdentity {
    /// Stable policy or selector ID.
    pub policy_id: SelectorId,
    /// Generic policy family.
    pub kind: ControllerPolicyKind,
    /// Active debug override used by the selector, when applicable.
    pub debug_mode: Option<OperatorSelectionDebugMode>,
    /// Policy identity schema version.
    pub version: u32,
}

impl ControllerPolicyIdentity {
    pub(super) fn from_iteration(iteration: &LnsIterationReport) -> Self {
        if let Some(evidence) = &iteration.neighborhood.operator_selection {
            return Self {
                policy_id: evidence.selector_id.clone(),
                kind: ControllerPolicyKind::SolverOperatorSelection {
                    policy: evidence.policy,
                },
                debug_mode: debug_override(evidence.debug_mode),
                version: 1,
            };
        }
        Self {
            policy_id: iteration
                .neighborhood
                .selector_id
                .clone()
                .unwrap_or_else(|| SelectorId::from("selector:direct-neighborhood")),
            kind: ControllerPolicyKind::DirectNeighborhoodSelector,
            debug_mode: None,
            version: 1,
        }
    }
}

/// Generic source of a controller observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ControllerPolicyKind {
    /// A solver-owned operator selector produced the selected neighborhood.
    SolverOperatorSelection {
        /// Concrete selector policy used for the decision.
        policy: OperatorSelectionPolicyKind,
    },
    /// A direct neighborhood selector produced the selected neighborhood.
    DirectNeighborhoodSelector,
}

/// Solver-state and repair-outcome features for one operator decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorControlState {
    /// LNS iteration number from the report.
    pub iteration: u64,
    /// Total deterministic iteration budget for the run.
    pub budget_iterations: u64,
    /// Remaining deterministic iteration budget after this attempt.
    pub remaining_iterations: u64,
    /// Stable producer or child selector ID that produced the neighborhood.
    pub selector_id: Option<SelectorId>,
    /// Generic size bucket requested by the selected neighborhood action.
    pub size_bucket: NeighborhoodSizeBucket,
    /// Destroy severity requested for this repair, when known.
    pub destroy_severity: Option<DestroySeverity>,
    /// Requested repair mode, when selected by sampling or operator policy.
    pub repair_mode: Option<RepairMode>,
    /// Requested repair budget, when selected by sampling or operator policy.
    pub repair_budget: Option<crate::CpSolveBudget>,
    /// Requested repair-candidate pool, when selected by sampling or operator policy.
    pub repair_pool: Option<RepairPoolOptions>,
    /// Solver-neutral repair operator family, when selected by an operator action.
    pub repair_operator_id: Option<RepairOperatorId>,
    /// Solver-neutral repair configuration, when selected by an operator action.
    pub repair_config_id: Option<RepairConfigId>,
    /// Count of dirty regions attached to the repair scope.
    pub dirty_region_count: usize,
    /// Current objective before repair.
    pub objective_score_before_repair: EvaluatedScore,
    /// Best objective known before repair.
    pub best_score_before_repair: EvaluatedScore,
    /// Best objective known after repair.
    pub best_score_after_repair: EvaluatedScore,
    /// Backend repair status.
    pub repair_status: LnsRepairStatus,
    /// Candidate score after authoritative apply/rescore, when available.
    pub candidate_score_after_apply: Option<EvaluatedScore>,
    /// Score delta from current objective to candidate score.
    pub score_delta: Option<ScoreDelta>,
    /// Number of evaluated repair candidates.
    pub candidate_evaluation_count: usize,
    /// Candidate-level trial evidence retained by the LNS report.
    pub candidate_evaluations: Vec<RepairCandidateEvaluation>,
    /// Independent checker status for the complete post-apply state.
    pub checker_status: CheckerStatus,
    /// Whether this attempt was accepted.
    pub accepted: bool,
    /// Whether this attempt produced a new best score.
    pub new_best: bool,
    /// Whether the backend proved local optimality for this scope.
    pub proved_local_optimal: ObservedValue<bool>,
    /// Difficulty and stagnation evidence used to shape this neighborhood.
    pub difficulty: Option<NeighborhoodDifficultyDecision>,
    /// Deterministic effort evidence for debugging and reward normalization.
    pub effort: ControllerEffort,
}

impl OperatorControlState {
    pub(super) fn from_iteration(
        report: &LnsReport,
        iteration: &LnsIterationReport,
        best_score_before_repair: EvaluatedScore,
        checker_status: CheckerStatus,
        effort: ControllerEffort,
    ) -> Self {
        let selected_action = iteration
            .neighborhood
            .operator_selection
            .as_ref()
            .map(OperatorSelectionEvidence::selected_action);
        let requested_free_entity_count = iteration.neighborhood.free_entities.len();
        let new_best =
            iteration.best_score.score.values() < best_score_before_repair.score.values();
        Self {
            iteration: iteration.iteration,
            budget_iterations: report.budget_iterations,
            remaining_iterations: report
                .budget_iterations
                .saturating_sub(iteration.iteration.saturating_add(1)),
            selector_id: iteration.neighborhood.selector_id.clone(),
            size_bucket: selected_action
                .and_then(|action| action.size_bucket)
                .unwrap_or_else(|| {
                    NeighborhoodSizeBucket::from_free_entity_count(requested_free_entity_count)
                }),
            destroy_severity: selected_action
                .and_then(|action| action.destroy_severity)
                .or_else(|| {
                    iteration
                        .neighborhood
                        .difficulty_decision
                        .as_ref()
                        .map(|decision| decision.severity.severity)
                }),
            repair_mode: iteration.neighborhood.sampled_repair_mode(),
            repair_budget: iteration.neighborhood.sampled_repair_budget(),
            repair_pool: iteration.neighborhood.sampled_repair_pool(),
            repair_operator_id: selected_action.map(|action| action.repair_operator_id.clone()),
            repair_config_id: selected_action.map(|action| action.repair_config_id.clone()),
            dirty_region_count: iteration.neighborhood.dirty_regions.len(),
            objective_score_before_repair: iteration.pre_repair_score.clone(),
            best_score_before_repair,
            best_score_after_repair: iteration.best_score.clone(),
            repair_status: iteration.repair_status.clone(),
            candidate_score_after_apply: iteration.post_apply_score.clone(),
            score_delta: iteration.score_delta.clone(),
            candidate_evaluation_count: iteration.candidate_evaluations.len(),
            candidate_evaluations: iteration.candidate_evaluations.clone(),
            checker_status,
            accepted: iteration.accepted,
            new_best,
            proved_local_optimal: local_optimality_proof_status(iteration),
            difficulty: iteration.neighborhood.difficulty_decision.clone(),
            effort,
        }
    }
}

/// Per-action selector record visible to future controllers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ControllerActionRecord {
    /// Operator action ID.
    pub operator_id: LnsOperatorId,
    /// Whether this action was eligible for the current decision.
    pub eligibility: OperatorEligibility,
    /// Static baseline weight.
    pub static_weight: u32,
    /// Current adaptive weight.
    pub current_weight: u32,
    /// Effective selection probability in per-mille.
    pub probability_per_mille: u16,
    /// Current segment evidence.
    pub segment: OperatorSegmentEvidence,
    /// Latest completed reward reaction.
    pub latest_reaction: Option<OperatorRewardReaction>,
    /// Whether this action was selected.
    pub selected: bool,
}

/// Typed selector decision evidence projected for controller datasets.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ControllerDecisionEvidence {
    /// Portfolio selector ID.
    pub selector_id: SelectorId,
    /// Effective policy after debug overrides.
    pub policy: OperatorSelectionPolicyKind,
    /// Debug override used for this decision.
    pub debug_mode: OperatorSelectionDebugMode,
    /// Selected action.
    pub selected_action: LnsOperatorAction,
    /// Selected row index inside [`Self::actions`].
    pub selected_record_index: u64,
    /// Number of eligible actions.
    pub eligible_count: usize,
    /// Number of ineligible actions.
    pub ineligible_count: usize,
    /// Weight used for the selected action.
    pub selected_weight: u32,
    /// Effective selection probability for the selected action.
    pub selected_probability_per_mille: u16,
    /// RNG stream that drove randomized selection or tie-breaking.
    pub rng: Option<RngEvidence>,
    /// Per-action rows in stable registration order.
    pub actions: Vec<ControllerActionRecord>,
}

impl ControllerDecisionEvidence {
    pub(super) fn from_operator_selection(evidence: &OperatorSelectionEvidence) -> Self {
        Self {
            selector_id: evidence.selector_id.clone(),
            policy: evidence.policy,
            debug_mode: evidence.debug_mode,
            selected_action: evidence.selected_action.clone(),
            selected_record_index: evidence.selected_record_index,
            eligible_count: evidence.eligible_count,
            ineligible_count: evidence.ineligible_count,
            selected_weight: evidence.selected_weight,
            selected_probability_per_mille: evidence.selected_probability_per_mille,
            rng: evidence.rng.clone(),
            actions: evidence
                .records
                .iter()
                .map(|record| ControllerActionRecord {
                    operator_id: record.operator_id.clone(),
                    eligibility: record.eligibility.clone(),
                    static_weight: record.static_weight,
                    current_weight: record.current_weight,
                    probability_per_mille: record.probability_per_mille,
                    segment: record.segment,
                    latest_reaction: record.latest_reaction,
                    selected: record.selected,
                })
                .collect(),
        }
    }

    pub(super) fn action_set_fingerprint(&self) -> ControllerActionSetFingerprint {
        let mut encoded = String::from("controller-action-set-v1");
        push_len_prefixed_identity_part(&mut encoded, self.selector_id.as_str());
        push_len_prefixed_identity_part(&mut encoded, self.policy.label());
        push_len_prefixed_identity_part(&mut encoded, &self.actions.len().to_string());
        for action in &self.actions {
            push_len_prefixed_identity_part(&mut encoded, action.operator_id.as_str());
            push_len_prefixed_identity_part(&mut encoded, &action.static_weight.to_string());
        }
        ControllerActionSetFingerprint::new(encoded)
    }
}

/// Reward event facts joined into a controller observation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorReward {
    /// Stable reward event ID.
    pub event_id: OperatorRewardEventId,
    /// Reward class before numeric points.
    pub reward_class: RewardClass,
    /// Numeric reward points.
    pub reward_points: RewardPoints,
    /// Reward-per-effort evidence, when available.
    pub reward_rate: Option<RewardRate>,
    /// Deterministic effort evidence.
    pub effort: RewardEffort,
    /// Explicit reward join keys.
    pub join_keys: OperatorRewardJoinKeys,
}

impl OperatorReward {
    pub(super) fn from_event(event: &OperatorRewardEvent) -> Self {
        Self {
            event_id: event.event_id.clone(),
            reward_class: event.reward_class,
            reward_points: event.reward_points,
            reward_rate: event.reward_rate,
            effort: event.effort,
            join_keys: event.join_keys.clone(),
        }
    }
}

/// Replay metadata needed to reproduce the selected action.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ControllerReplayMetadata {
    /// Seed supplied by run metadata.
    pub run_seed: u64,
    /// Seed retained in the LNS report.
    pub report_seed: u64,
    /// Deterministic iteration budget.
    pub budget_iterations: u64,
    /// RNG evidence for the decision stream, when randomized selection was used.
    pub rng: Option<RngEvidence>,
}

fn local_optimality_proof_status(iteration: &LnsIterationReport) -> ObservedValue<bool> {
    if iteration.neighborhood.sampled_repair_mode() == Some(RepairMode::LocalOptimalityProof) {
        return ObservedValue::reported(matches!(
            iteration.repair_status,
            LnsRepairStatus::Built {
                outcome: crate::LnsBuiltRepairStatus::Repaired,
                ..
            }
        ));
    }
    ObservedValue::unavailable(ObservabilityMissingReason::NotCapturedInReport)
}

const fn debug_override(
    debug_mode: OperatorSelectionDebugMode,
) -> Option<OperatorSelectionDebugMode> {
    match debug_mode {
        OperatorSelectionDebugMode::None => None,
        OperatorSelectionDebugMode::ForceRoundRobin
        | OperatorSelectionDebugMode::ForceStaticWeighted => Some(debug_mode),
    }
}
