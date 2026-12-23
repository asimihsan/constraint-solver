// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reward classes, points, rates, and segments.

#[path = "value/objective.rs"]
mod objective;

pub use objective::RewardObjectiveDelta;

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use crate::observability::CheckerStatus;

use super::super::super::NeighborhoodOutcomeKind;

/// Whether a reward row accounts for an attempted repair or only a sampled
/// alternative that did not receive repair budget.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RewardAccountingScope {
    /// The selected sample was repaired and evaluated by the domain.
    RepairedAndEvaluated,
    /// The sample was ranked but not selected for repair.
    SampledNotRepaired,
}

impl RewardAccountingScope {
    /// Stable label used in deterministic reward-event IDs.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::RepairedAndEvaluated => "repaired-and-evaluated",
            Self::SampledNotRepaired => "sampled-not-repaired",
        }
    }
}

/// Reward category before numeric reward-table points are applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RewardClass {
    /// The operator produced a new best domain-owned score.
    NewGlobalBest,
    /// The operator produced an accepted improvement over the current score.
    AcceptedImprovement,
    /// The operator produced an accepted diversifying or plateau move.
    AcceptedNonImproving,
    /// The operator produced a candidate rejected after domain scoring.
    Rejected,
    /// The operator produced a candidate rejected by search memory.
    RejectedByMemory,
    /// The backend proved or reported infeasibility for the selected repair.
    Infeasible,
    /// The backend could not support the selected repair request.
    Unsupported,
    /// The domain could not build a valid repair subproblem.
    BuildFailed,
    /// The selected repair timed out or stopped without a candidate.
    Timeout,
    /// The sample was observed by the sampler/ranker but was not repaired.
    SampledNotRepaired,
}

impl RewardClass {
    /// Maps selected-neighborhood feedback to reward class.
    #[must_use]
    pub const fn from_outcome(outcome: &NeighborhoodOutcomeKind) -> Self {
        match outcome {
            NeighborhoodOutcomeKind::NewBest => Self::NewGlobalBest,
            NeighborhoodOutcomeKind::AcceptedImprovement => Self::AcceptedImprovement,
            NeighborhoodOutcomeKind::AcceptedNonImprovement => Self::AcceptedNonImproving,
            NeighborhoodOutcomeKind::Rejected => Self::Rejected,
            NeighborhoodOutcomeKind::RejectedByMemory => Self::RejectedByMemory,
            NeighborhoodOutcomeKind::Infeasible => Self::Infeasible,
            NeighborhoodOutcomeKind::Unsupported => Self::Unsupported,
            NeighborhoodOutcomeKind::BuildFailed => Self::BuildFailed,
            NeighborhoodOutcomeKind::Timeout => Self::Timeout,
        }
    }

    /// Returns true when the domain accepted the repaired state.
    #[must_use]
    pub const fn accepted(self) -> bool {
        match self {
            Self::NewGlobalBest | Self::AcceptedImprovement | Self::AcceptedNonImproving => true,
            Self::Rejected
            | Self::RejectedByMemory
            | Self::Infeasible
            | Self::Unsupported
            | Self::BuildFailed
            | Self::Timeout
            | Self::SampledNotRepaired => false,
        }
    }
}

/// Numeric reward points with quality and reliability kept separate.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RewardPoints {
    /// Score or gap reward.
    pub quality: i64,
    /// Feasibility, solved-rate, timeout, and checker reward.
    pub reliability: i64,
}

impl RewardPoints {
    /// Creates separated reward points.
    #[must_use]
    pub const fn new(quality: i64, reliability: i64) -> Self {
        Self {
            quality,
            reliability,
        }
    }

    /// Returns the saturated combined reward.
    #[must_use]
    pub const fn total(self) -> i64 {
        self.quality.saturating_add(self.reliability)
    }

    /// Adds two reward vectors component-wise.
    #[must_use]
    pub const fn saturating_add(self, other: Self) -> Self {
        Self {
            quality: self.quality.saturating_add(other.quality),
            reliability: self.reliability.saturating_add(other.reliability),
        }
    }

    /// Normalizes reward by deterministic effort evidence.
    #[must_use]
    pub fn rate_per_effort(self, effort: &RewardEffort) -> Option<RewardRate> {
        RewardRate::new(self.total(), effort.effort_units()?)
    }
}

/// Deterministic reward-per-effort rate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RewardRate {
    /// Combined quality and reliability reward points.
    pub reward_points: i64,
    /// Deterministic effort units used as the denominator.
    pub effort_units: u64,
    /// Reward points per thousand effort units.
    pub points_per_thousand_effort: i64,
}

impl RewardRate {
    /// Creates a deterministic rate row.
    #[must_use]
    pub fn new(reward_points: i64, effort_units: u64) -> Option<Self> {
        if effort_units == 0 {
            return None;
        }
        let scaled = (i128::from(reward_points) * 1_000_i128)
            .checked_div(i128::from(effort_units))
            .unwrap_or(0);
        Some(Self {
            reward_points,
            effort_units,
            points_per_thousand_effort: saturating_i128_to_i64(scaled),
        })
    }
}

/// Deterministic effort evidence used to normalize rewards.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RewardEffort {
    /// Deterministic or measured wall-time evidence, when available.
    pub deterministic_time_ms: Option<u64>,
    /// Count of typed failure facts involved in the attempt.
    pub failure_count: Option<u64>,
    /// Count of scoped assignments or choices evaluated.
    pub assignment_count: Option<u64>,
    /// Count of repair candidates evaluated by the domain.
    pub candidate_count: usize,
}

impl RewardEffort {
    /// Creates effort evidence from evaluated candidate count.
    #[must_use]
    pub const fn from_candidate_count(candidate_count: usize) -> Self {
        Self {
            deterministic_time_ms: None,
            failure_count: None,
            assignment_count: None,
            candidate_count,
        }
    }

    /// Attaches deterministic time evidence.
    #[must_use]
    pub const fn with_deterministic_time_ms(mut self, time_ms: u64) -> Self {
        self.deterministic_time_ms = Some(time_ms);
        self
    }

    /// Attaches failure-count evidence.
    #[must_use]
    pub const fn with_failure_count(mut self, failure_count: u64) -> Self {
        self.failure_count = Some(failure_count);
        self
    }

    /// Attaches assignment-count evidence.
    #[must_use]
    pub const fn with_assignment_count(mut self, assignment_count: u64) -> Self {
        self.assignment_count = Some(assignment_count);
        self
    }

    /// Combines all available deterministic effort evidence into one unit
    /// count for rate normalization.
    #[must_use]
    pub fn effort_units(self) -> Option<u64> {
        let mut units = 0_u64;
        for value in [
            self.deterministic_time_ms,
            self.failure_count,
            self.assignment_count,
            Some(u64::try_from(self.candidate_count).unwrap_or(u64::MAX)),
        ]
        .into_iter()
        .flatten()
        {
            units = units.saturating_add(value);
        }
        (units > 0).then_some(units)
    }
}

/// Configured reward table used to convert reward classes into reward points.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorRewardTable {
    /// Reward for a new global best.
    pub new_best: RewardPoints,
    /// Reward for an accepted current-score improvement.
    pub accepted_improvement: RewardPoints,
    /// Reward for an accepted diversifying or plateau move.
    pub accepted_non_improving: RewardPoints,
    /// Reward for an ordinary rejected candidate.
    pub rejected: RewardPoints,
    /// Reward for a memory-rejected candidate.
    pub rejected_by_memory: RewardPoints,
    /// Reward for infeasibility.
    pub infeasible: RewardPoints,
    /// Reward for unsupported repairs.
    pub unsupported: RewardPoints,
    /// Reward for build failures.
    pub build_failed: RewardPoints,
    /// Reward for repair timeouts.
    pub timeout: RewardPoints,
    /// Neutral reward for alternatives sampled but not repaired.
    pub sampled_not_repaired: RewardPoints,
    /// Checker-valid bonus applied to repaired/evaluated rows.
    pub checker_valid_bonus: RewardPoints,
    /// Checker-invalid penalty applied to repaired/evaluated rows.
    pub checker_invalid_penalty: RewardPoints,
}

impl OperatorRewardTable {
    /// Opinionated default suitable for segmented roulette before bandits.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self {
            new_best: RewardPoints::new(100, 20),
            accepted_improvement: RewardPoints::new(40, 10),
            accepted_non_improving: RewardPoints::new(5, 5),
            rejected: RewardPoints::new(-10, 2),
            rejected_by_memory: RewardPoints::new(-15, -5),
            infeasible: RewardPoints::new(0, -10),
            unsupported: RewardPoints::new(0, -30),
            build_failed: RewardPoints::new(0, -30),
            timeout: RewardPoints::new(0, -30),
            sampled_not_repaired: RewardPoints::new(0, 0),
            checker_valid_bonus: RewardPoints::new(0, 5),
            checker_invalid_penalty: RewardPoints::new(-100, -100),
        }
    }

    /// Returns the points for one class plus checker evidence.
    #[must_use]
    pub const fn points_for(
        self,
        reward_class: RewardClass,
        checker_status: CheckerStatus,
    ) -> RewardPoints {
        let base = match reward_class {
            RewardClass::NewGlobalBest => self.new_best,
            RewardClass::AcceptedImprovement => self.accepted_improvement,
            RewardClass::AcceptedNonImproving => self.accepted_non_improving,
            RewardClass::Rejected => self.rejected,
            RewardClass::RejectedByMemory => self.rejected_by_memory,
            RewardClass::Infeasible => self.infeasible,
            RewardClass::Unsupported => self.unsupported,
            RewardClass::BuildFailed => self.build_failed,
            RewardClass::Timeout => self.timeout,
            RewardClass::SampledNotRepaired => self.sampled_not_repaired,
        };
        match checker_status {
            CheckerStatus::NotRun => base,
            CheckerStatus::Valid => base.saturating_add(self.checker_valid_bonus),
            CheckerStatus::Invalid { .. } => base.saturating_add(self.checker_invalid_penalty),
        }
    }
}

impl Default for OperatorRewardTable {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Deterministic smoothing factor used when updating segment rewards.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RewardReaction {
    /// Alpha in per-mille: `200` means 20% new observation, 80% previous value.
    pub smoothing_per_mille: u16,
}

impl RewardReaction {
    /// Creates a bounded deterministic reaction factor.
    #[must_use]
    pub const fn new(smoothing_per_mille: u16) -> Self {
        let bounded = if smoothing_per_mille > 1_000 {
            1_000
        } else {
            smoothing_per_mille
        };
        Self {
            smoothing_per_mille: bounded,
        }
    }

    /// Default mild smoothing for deterministic segmented roulette.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self::new(200)
    }

    pub(super) fn smooth(self, previous: i64, observed: i64) -> i64 {
        let alpha = i128::from(self.smoothing_per_mille);
        let retained = 1_000_i128 - alpha;
        let smoothed = (i128::from(previous) * retained + i128::from(observed) * alpha)
            .checked_div(1_000_i128)
            .unwrap_or(0);
        saturating_i128_to_i64(smoothed)
    }
}

impl Default for RewardReaction {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Deterministic segment sizing policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RewardSegmentPolicy {
    /// Number of LNS iterations per reward segment.
    pub events_per_segment: NonZeroU64,
}

impl RewardSegmentPolicy {
    /// Creates a segment policy.
    #[must_use]
    pub const fn new(events_per_segment: NonZeroU64) -> Self {
        Self { events_per_segment }
    }

    /// Default segment length for stable early ALNS feedback.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self::new(default_segment_event_count())
    }

    /// Returns the segment index for an iteration.
    #[must_use]
    pub fn segment_index(self, iteration: u64) -> u64 {
        iteration
            .checked_div(self.events_per_segment.get())
            .unwrap_or(0)
    }
}

impl Default for RewardSegmentPolicy {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Per-operator reward segment after deterministic smoothing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RewardSegment {
    /// Segment index.
    pub index: u64,
    /// Number of reward events applied to this segment.
    pub event_count: u64,
    /// Raw quality reward sum inside the segment.
    pub quality_reward_sum: i64,
    /// Raw reliability reward sum inside the segment.
    pub reliability_reward_sum: i64,
    /// Smoothed quality reward after this segment's latest event.
    pub smoothed_quality_reward: i64,
    /// Smoothed reliability reward after this segment's latest event.
    pub smoothed_reliability_reward: i64,
}

impl RewardSegment {
    /// Creates an empty segment.
    #[must_use]
    pub const fn new(index: u64) -> Self {
        Self {
            index,
            event_count: 0,
            quality_reward_sum: 0,
            reliability_reward_sum: 0,
            smoothed_quality_reward: 0,
            smoothed_reliability_reward: 0,
        }
    }

    pub(super) fn record(&mut self, reward: RewardPoints, reaction: RewardReaction) {
        self.event_count = self.event_count.saturating_add(1);
        self.quality_reward_sum = self.quality_reward_sum.saturating_add(reward.quality);
        self.reliability_reward_sum = self
            .reliability_reward_sum
            .saturating_add(reward.reliability);
        self.smoothed_quality_reward =
            reaction.smooth(self.smoothed_quality_reward, reward.quality);
        self.smoothed_reliability_reward =
            reaction.smooth(self.smoothed_reliability_reward, reward.reliability);
    }
}

pub(super) fn saturating_i128_to_i64(value: i128) -> i64 {
    i64::try_from(value).unwrap_or_else(|_error| {
        if value.is_positive() {
            i64::MAX
        } else {
            i64::MIN
        }
    })
}

const fn default_segment_event_count() -> NonZeroU64 {
    match NonZeroU64::new(16) {
        Some(value) => value,
        None => NonZeroU64::MIN,
    }
}
