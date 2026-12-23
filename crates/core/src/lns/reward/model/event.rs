// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reward events, summaries, and public configuration.

use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    ControllerObservationId, ModelSourceId, NeighborhoodSampleId, OperatorRewardEventId,
    RepairCandidateId, ScoreArithmeticError,
    observability::{CheckerStatus, RunMetadata},
};

use super::super::super::LnsRepairStatus;
use super::{
    credit::OperatorCreditAssignment,
    value::{
        OperatorRewardTable, RewardAccountingScope, RewardClass, RewardEffort,
        RewardObjectiveDelta, RewardPoints, RewardRate, RewardReaction, RewardSegment,
        RewardSegmentPolicy,
    },
};

/// Serialization version for operator reward events.
pub const OPERATOR_REWARD_EVENT_SCHEMA_VERSION: u32 = 5;

/// Explicit join keys carried by every reward event.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorRewardJoinKeys {
    /// Model or fixture hash that identifies the run.
    pub model_hash: ModelSourceId,
    /// Deterministic run seed.
    pub seed: u64,
    /// LNS iteration.
    pub iteration: u64,
    /// Sampled-neighborhood ID, when the neighborhood came from sampling.
    pub neighborhood_sample_id: Option<NeighborhoodSampleId>,
    /// Repair-pool candidate ID, when a candidate was evaluated.
    pub repair_candidate_id: Option<RepairCandidateId>,
    /// Checker status attached to this reward row.
    pub checker_status: CheckerStatus,
    /// Future adaptive-controller observation row.
    pub controller_observation_id: Option<ControllerObservationId>,
}

/// One deterministic reward event.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorRewardEvent {
    /// Version of this serialized reward-event schema.
    pub schema_version: u32,
    /// Stable event ID.
    pub event_id: OperatorRewardEventId,
    /// Run metadata.
    pub run: RunMetadata,
    /// LNS iteration.
    pub iteration: u64,
    /// Segment index used for deterministic updates.
    pub segment_index: u64,
    /// Accounting scope.
    pub accounting_scope: RewardAccountingScope,
    /// Operator credit key.
    pub credit: OperatorCreditAssignment,
    /// Outcome class before numeric reward-table points.
    pub reward_class: RewardClass,
    /// Numeric reward points.
    pub reward_points: RewardPoints,
    /// Reward-per-effort evidence, when deterministic effort is available.
    pub reward_rate: Option<RewardRate>,
    /// Checked domain-owned objective delta.
    pub objective_delta: Option<RewardObjectiveDelta>,
    /// Typed arithmetic failure when no objective delta could be represented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objective_delta_error: Option<ScoreArithmeticError>,
    /// Exact selected/applied proposal occurrence; never a representative candidate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_proposal: Option<crate::LnsProposalDecisionIdentity>,
    /// Exact already-computed owned deltas for the selected proposal.
    ///
    /// `Some(Vec::new())` means objective capture was enabled but no owned
    /// component moved; `None` means objective capture was disabled or no
    /// selected/applied proposal exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_objective_deltas: Option<Vec<crate::OwnedObjectiveDelta>>,
    /// Deterministic effort evidence.
    pub effort: RewardEffort,
    /// Backend repair status for repaired/evaluated rows.
    pub repair_status: Option<LnsRepairStatus>,
    /// Checker status supplied by the caller.
    pub checker_status: CheckerStatus,
    /// Whether the repaired state was accepted by the domain/search policy.
    pub accepted: bool,
    /// Number of repair candidates evaluated for the selected neighborhood.
    pub candidate_count: usize,
    /// Explicit join keys.
    pub join_keys: OperatorRewardJoinKeys,
    /// Reward table used to compute this event.
    pub reward_table: OperatorRewardTable,
}

/// Reward-event schema or selected-proposal evidence was invalid.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum OperatorRewardEventValidationError {
    /// The serialized event version is stale or unsupported.
    #[error("unsupported operator reward event version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version carried by the event.
        actual: u32,
    },
    /// Owned deltas were present without an exact selected proposal.
    #[error("operator reward owned deltas require an exact selected proposal")]
    OwnedDeltasWithoutSelectedProposal,
    /// A sampled-not-repaired row incorrectly carried selected proposal evidence.
    #[error("sampled-not-repaired reward row cannot carry selected proposal evidence")]
    SampledRowHasSelectedProposal,
}

impl OperatorRewardEvent {
    /// Validates the versioned reward envelope and additive proposal evidence.
    pub fn validate(&self) -> Result<(), OperatorRewardEventValidationError> {
        if self.schema_version != OPERATOR_REWARD_EVENT_SCHEMA_VERSION {
            return Err(OperatorRewardEventValidationError::UnsupportedVersion {
                expected: OPERATOR_REWARD_EVENT_SCHEMA_VERSION,
                actual: self.schema_version,
            });
        }
        if self.selected_proposal.is_none() && self.owned_objective_deltas.is_some() {
            return Err(OperatorRewardEventValidationError::OwnedDeltasWithoutSelectedProposal);
        }
        if self.accounting_scope == RewardAccountingScope::SampledNotRepaired
            && (self.selected_proposal.is_some() || self.owned_objective_deltas.is_some())
        {
            return Err(OperatorRewardEventValidationError::SampledRowHasSelectedProposal);
        }
        Ok(())
    }
}

/// Per-credit summary consumed by future selectors.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorRewardSummary {
    /// Operator credit key.
    pub credit: OperatorCreditAssignment,
    /// Number of events recorded for this credit key.
    pub event_count: u64,
    /// Number of repaired-and-evaluated events.
    pub repaired_event_count: u64,
    /// Number of sampled-but-not-repaired events.
    pub sampled_not_repaired_event_count: u64,
    /// Raw quality reward total.
    pub quality_reward_sum: i64,
    /// Raw reliability reward total.
    pub reliability_reward_sum: i64,
    /// Latest segment state for this credit key.
    pub current_segment: RewardSegment,
}

impl OperatorRewardSummary {
    pub(in crate::lns::reward) const fn new(
        credit: OperatorCreditAssignment,
        segment_index: u64,
    ) -> Self {
        Self {
            credit,
            event_count: 0,
            repaired_event_count: 0,
            sampled_not_repaired_event_count: 0,
            quality_reward_sum: 0,
            reliability_reward_sum: 0,
            current_segment: RewardSegment::new(segment_index),
        }
    }

    pub(in crate::lns::reward) fn record(
        &mut self,
        event: &OperatorRewardEvent,
        reaction: RewardReaction,
    ) {
        self.event_count = self.event_count.saturating_add(1);
        match event.accounting_scope {
            RewardAccountingScope::RepairedAndEvaluated => {
                self.repaired_event_count = self.repaired_event_count.saturating_add(1);
            }
            RewardAccountingScope::SampledNotRepaired => {
                self.sampled_not_repaired_event_count =
                    self.sampled_not_repaired_event_count.saturating_add(1);
            }
        }
        self.quality_reward_sum = self
            .quality_reward_sum
            .saturating_add(event.reward_points.quality);
        self.reliability_reward_sum = self
            .reliability_reward_sum
            .saturating_add(event.reward_points.reliability);
        if self.current_segment.index != event.segment_index {
            self.current_segment = RewardSegment::new(event.segment_index);
        }
        self.current_segment.record(event.reward_points, reaction);
    }
}

/// How many detailed reward events an in-memory ledger retains.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RewardEventRetention {
    /// Retain no detailed events after updating summaries.
    SummaryOnly,
    /// Retain the latest bounded suffix of detailed events.
    Bounded {
        /// Maximum number of detailed events retained in memory.
        max_events: NonZeroUsize,
    },
    /// Retain every detailed event in memory.
    RetainAll,
}

impl RewardEventRetention {
    /// Opinionated default that keeps recent traceability without unbounded
    /// in-memory growth.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self::Bounded {
            max_events: default_retained_reward_events(),
        }
    }
}

impl Default for RewardEventRetention {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Reward-ledger configuration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, bon::Builder)]
pub struct OperatorRewardConfig {
    /// Reward table used for events and segment updates.
    #[builder(default = OperatorRewardTable::robust_default())]
    pub reward_table: OperatorRewardTable,
    /// Segment smoothing reaction.
    #[builder(default = RewardReaction::robust_default())]
    pub reaction: RewardReaction,
    /// Segment sizing policy.
    #[builder(default = RewardSegmentPolicy::robust_default())]
    pub segment_policy: RewardSegmentPolicy,
    /// Detailed reward-event retention policy for in-memory ledgers.
    #[builder(default = RewardEventRetention::robust_default())]
    pub event_retention: RewardEventRetention,
}

impl OperatorRewardConfig {
    /// Opinionated default configuration for robust generic ALNS accounting.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self {
            reward_table: OperatorRewardTable::robust_default(),
            reaction: RewardReaction::robust_default(),
            segment_policy: RewardSegmentPolicy::robust_default(),
            event_retention: RewardEventRetention::robust_default(),
        }
    }
}

impl Default for OperatorRewardConfig {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Caller-supplied context for one reward recording operation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, bon::Builder)]
pub struct OperatorRewardObservation {
    /// Run metadata shared by emitted reward events.
    pub run: RunMetadata,
    /// Checker status supplied by the domain or harness.
    #[builder(default = CheckerStatus::NotRun)]
    pub checker_status: CheckerStatus,
    /// Deterministic effort evidence for reward normalization.
    #[builder(default)]
    pub effort: RewardEffort,
    /// Optional future controller-observation join key.
    pub controller_observation_id: Option<ControllerObservationId>,
}

impl OperatorRewardObservation {
    /// Creates an observation with no checker, effort, or controller joins.
    #[must_use]
    pub fn new(run: RunMetadata) -> Self {
        Self {
            run,
            checker_status: CheckerStatus::NotRun,
            effort: RewardEffort::default(),
            controller_observation_id: None,
        }
    }
}

pub(in crate::lns::reward) struct RewardEventIdentity<'identity> {
    pub run: &'identity RunMetadata,
    pub iteration: u64,
    pub ordinal: usize,
    pub scope: RewardAccountingScope,
    pub sample_id: Option<&'identity NeighborhoodSampleId>,
    pub repair_candidate_id: Option<&'identity RepairCandidateId>,
    pub controller_observation_id: Option<&'identity ControllerObservationId>,
}

pub(in crate::lns::reward) fn reward_event_id(
    identity: RewardEventIdentity<'_>,
) -> OperatorRewardEventId {
    let mut encoded = String::from("reward");
    push_identity_part(&mut encoded, identity.run.model_id.as_str());
    push_identity_part(&mut encoded, &identity.run.seed.to_string());
    push_identity_part(&mut encoded, &identity.iteration.to_string());
    push_identity_part(&mut encoded, &identity.ordinal.to_string());
    push_identity_part(&mut encoded, identity.scope.label());
    push_identity_part(
        &mut encoded,
        identity
            .sample_id
            .map_or("sample:none", NeighborhoodSampleId::as_str),
    );
    push_identity_part(
        &mut encoded,
        identity
            .repair_candidate_id
            .map_or("candidate:none", RepairCandidateId::as_str),
    );
    push_identity_part(
        &mut encoded,
        identity
            .controller_observation_id
            .map_or("controller:none", ControllerObservationId::as_str),
    );
    OperatorRewardEventId::new(encoded)
}

fn push_identity_part(encoded: &mut String, value: &str) {
    encoded.push('|');
    encoded.push_str(&value.len().to_string());
    encoded.push(':');
    encoded.push_str(value);
}

const fn default_retained_reward_events() -> NonZeroUsize {
    match NonZeroUsize::new(4_096) {
        Some(value) => value,
        None => NonZeroUsize::MIN,
    }
}
