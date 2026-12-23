// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Projection entry points for controller observations.

use serde::{Deserialize, Serialize};

use crate::{
    ControllerActionSetFingerprint, ControllerObservationId,
    ids::push_len_prefixed_identity_part,
    lns::{LnsOperatorAction, LnsReport, OperatorRewardEvent, RewardEffort},
    observability::{CheckerStatus, RunMetadata, RuntimeMetrics},
};

use super::types::{
    CONTROLLER_FEATURE_SCHEMA_VERSION, ControllerDecisionEvidence, ControllerEffort,
    ControllerObservationError, ControllerPolicyIdentity, ControllerReplayMetadata,
    OperatorControlState, OperatorReward,
};

/// Borrowed inputs used to project one LNS iteration into a controller row.
pub struct ControllerObservationInput<'input> {
    /// Run identity and benchmark metadata.
    pub run: &'input RunMetadata,
    /// Full LNS report, used to recover previous best score and run budget.
    pub report: &'input LnsReport,
    /// Zero-based index into [`LnsReport::iterations`].
    pub iteration_index: usize,
    /// Checker status for the complete post-apply state, when known.
    pub checker_status: CheckerStatus,
    /// Deterministic effort evidence attached to this observation.
    pub effort: ControllerEffort,
    /// Reward rows that may join to this observation.
    pub reward_events: &'input [OperatorRewardEvent],
}

impl<'input> ControllerObservationInput<'input> {
    /// Creates an observation request for one report iteration.
    #[must_use]
    pub const fn new(
        run: &'input RunMetadata,
        report: &'input LnsReport,
        iteration_index: usize,
    ) -> Self {
        Self {
            run,
            report,
            iteration_index,
            checker_status: CheckerStatus::NotRun,
            effort: ControllerEffort::unavailable(),
            reward_events: &[],
        }
    }

    /// Attaches checker status for the complete post-apply domain state.
    #[must_use]
    pub const fn with_checker_status(mut self, checker_status: CheckerStatus) -> Self {
        self.checker_status = checker_status;
        self
    }

    /// Attaches deterministic reward-effort evidence.
    #[must_use]
    pub const fn with_reward_effort(mut self, effort: RewardEffort) -> Self {
        self.effort.reward = effort;
        self
    }

    /// Attaches runtime effort fields exposed by the harness or backend.
    #[must_use]
    pub const fn with_runtime_metrics(mut self, runtime: &RuntimeMetrics) -> Self {
        self.effort.backend_deterministic_effort = runtime.deterministic_effort;
        self.effort.propagations = runtime.propagations;
        self
    }

    /// Attaches reward events that should be joined when their keys match.
    ///
    /// For batch export, prefer passing events already scoped to this run and
    /// iteration. The projection still filters mismatches so callers can safely
    /// reuse retained reward-ledger rows during small dev/debug runs.
    #[must_use]
    pub const fn with_reward_events(
        mut self,
        reward_events: &'input [OperatorRewardEvent],
    ) -> Self {
        self.reward_events = reward_events;
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
struct ControllerFeatureSchema;

impl TryFrom<u32> for ControllerFeatureSchema {
    type Error = UnsupportedControllerFeatureSchema;

    fn try_from(actual: u32) -> Result<Self, Self::Error> {
        if actual == CONTROLLER_FEATURE_SCHEMA_VERSION {
            Ok(Self)
        } else {
            Err(UnsupportedControllerFeatureSchema {
                actual,
                expected: CONTROLLER_FEATURE_SCHEMA_VERSION,
            })
        }
    }
}

impl From<ControllerFeatureSchema> for u32 {
    fn from(_: ControllerFeatureSchema) -> Self {
        CONTROLLER_FEATURE_SCHEMA_VERSION
    }
}

#[derive(Debug, thiserror::Error)]
#[error("unsupported controller feature schema version {actual}; expected {expected}")]
struct UnsupportedControllerFeatureSchema {
    actual: u32,
    expected: u32,
}

/// One replayable state/action/reward row for future LNS operator controllers.
#[expect(
    clippy::partial_pub_fields,
    reason = "the checked feature schema is private while controller telemetry payloads are readable"
)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ControllerObservation {
    /// Stable observation ID used by rewards and future offline datasets.
    pub observation_id: ControllerObservationId,
    feature_schema_version: ControllerFeatureSchema,
    /// Run identity and benchmark metadata.
    pub run: RunMetadata,
    /// Policy identity that produced or named this observation.
    pub policy: ControllerPolicyIdentity,
    /// Solver-state features visible at the selected repair attempt.
    pub state: OperatorControlState,
    /// Selected action, when the neighborhood was chosen by an operator selector.
    pub selected_action: Option<LnsOperatorAction>,
    /// Fingerprint of the visible action set, when selector evidence exists.
    pub action_set_fingerprint: Option<ControllerActionSetFingerprint>,
    /// Full decision evidence from the operator selector, when available.
    pub decision: Option<ControllerDecisionEvidence>,
    /// Reward rows joined to this observation.
    pub rewards: Vec<OperatorReward>,
    /// Replay metadata from deterministic solver RNG contracts.
    pub replay: ControllerReplayMetadata,
}

impl ControllerObservation {
    /// Version of the feature schema represented by this row.
    #[must_use]
    pub fn feature_schema_version(&self) -> u32 {
        self.feature_schema_version.into()
    }

    /// Builds the stable observation ID for one run and LNS iteration number.
    ///
    /// Call this before reward-ledger recording when the reward event should
    /// join back to the controller observation that will be projected later.
    #[must_use]
    pub fn id_for(run: &RunMetadata, iteration: u64) -> ControllerObservationId {
        let mut encoded = String::from("controller-observation");
        push_len_prefixed_identity_part(&mut encoded, &run.solver_version);
        push_len_prefixed_identity_part(&mut encoded, run.model_family.as_str());
        push_len_prefixed_identity_part(&mut encoded, run.instance_id.as_str());
        push_len_prefixed_identity_part(&mut encoded, run.model_id.as_str());
        push_len_prefixed_identity_part(&mut encoded, &run.seed.to_string());
        push_len_prefixed_identity_part(&mut encoded, run.run_tier.label());
        push_len_prefixed_identity_part(
            &mut encoded,
            run.manifest_row
                .as_ref()
                .map_or("manifest:none", crate::ModelSourceId::as_str),
        );
        push_len_prefixed_identity_part(&mut encoded, &iteration.to_string());
        ControllerObservationId::new(encoded)
    }

    /// Projects one retained LNS report iteration into controller-ready telemetry.
    pub fn from_report(
        input: ControllerObservationInput<'_>,
    ) -> Result<Self, ControllerObservationError> {
        let Some(iteration) = input.report.iterations.get(input.iteration_index) else {
            return Err(ControllerObservationError::IterationIndexOutOfBounds {
                index: input.iteration_index,
                iteration_count: input.report.iterations.len(),
            });
        };
        let observation_id = Self::id_for(input.run, iteration.iteration);
        let best_score_before_repair =
            best_score_before_iteration(input.report, input.iteration_index);
        let selected_action = iteration
            .neighborhood
            .operator_selection
            .as_ref()
            .map(|evidence| evidence.selected_action.clone());
        let decision = iteration
            .neighborhood
            .operator_selection
            .as_ref()
            .map(ControllerDecisionEvidence::from_operator_selection);
        let action_set_fingerprint = decision
            .as_ref()
            .map(ControllerDecisionEvidence::action_set_fingerprint);
        let rewards = joined_rewards(&input, iteration.iteration, &observation_id);
        let replay = ControllerReplayMetadata {
            run_seed: input.run.seed,
            report_seed: input.report.seed,
            budget_iterations: input.report.budget_iterations,
            rng: decision.as_ref().and_then(|evidence| evidence.rng.clone()),
        };
        Ok(Self {
            observation_id,
            feature_schema_version: ControllerFeatureSchema,
            run: input.run.clone(),
            policy: ControllerPolicyIdentity::from_iteration(iteration),
            state: OperatorControlState::from_iteration(
                input.report,
                iteration,
                best_score_before_repair,
                input.checker_status,
                input.effort,
            ),
            selected_action,
            action_set_fingerprint,
            decision,
            rewards,
            replay,
        })
    }
}

fn best_score_before_iteration(
    report: &LnsReport,
    iteration_index: usize,
) -> crate::EvaluatedScore {
    iteration_index
        .checked_sub(1)
        .and_then(|previous_index| report.iterations.get(previous_index))
        .map_or_else(
            || report.seed_score.clone(),
            |previous| previous.best_score.clone(),
        )
}

fn joined_rewards(
    input: &ControllerObservationInput<'_>,
    iteration: u64,
    observation_id: &ControllerObservationId,
) -> Vec<OperatorReward> {
    input
        .reward_events
        .iter()
        .filter(|event| reward_matches(input.run, iteration, observation_id, event))
        .map(OperatorReward::from_event)
        .collect()
}

fn reward_matches(
    run: &RunMetadata,
    iteration: u64,
    observation_id: &ControllerObservationId,
    event: &OperatorRewardEvent,
) -> bool {
    if &event.run != run {
        return false;
    }
    if event.iteration != iteration {
        return false;
    }
    event
        .join_keys
        .controller_observation_id
        .as_ref()
        .is_none_or(|joined| joined == observation_id)
}
