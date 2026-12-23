// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public model types for deterministic LNS difficulty control.

use serde::{Deserialize, Serialize};

use crate::lns::NeighborhoodOutcomeKind;

/// Target solved-rate band expressed as per-mille integers.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TargetSolvedRateBand {
    /// Lower acceptable solved-rate bound in per-mille.
    pub min_per_mille: u16,
    /// Upper acceptable solved-rate bound in per-mille.
    pub max_per_mille: u16,
}

impl TargetSolvedRateBand {
    /// Creates a solved-rate band, normalizing invalid bounds.
    #[must_use]
    pub const fn new(requested_min_per_mille: u16, requested_max_per_mille: u16) -> Self {
        let bounded_min_per_mille = if requested_min_per_mille > 1000 {
            1000
        } else {
            requested_min_per_mille
        };
        let bounded_max_per_mille = if requested_max_per_mille > 1000 {
            1000
        } else {
            requested_max_per_mille
        };
        if bounded_min_per_mille > bounded_max_per_mille {
            Self {
                min_per_mille: bounded_max_per_mille,
                max_per_mille: bounded_min_per_mille,
            }
        } else {
            Self {
                min_per_mille: bounded_min_per_mille,
                max_per_mille: bounded_max_per_mille,
            }
        }
    }

    /// Default band that treats roughly one-third to two-thirds solved as healthy.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self::new(333, 667)
    }
}

/// Policy for target neighborhood size.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodSizePolicy {
    /// Minimum target free-entity count.
    pub min_entities: usize,
    /// Maximum target free-entity count.
    pub max_entities: usize,
    /// Initial target free-entity count.
    pub initial_entities: usize,
    /// Size increment when the policy grows.
    pub growth_step: usize,
    /// Size decrement when the policy shrinks.
    pub shrink_step: usize,
    /// Solved-rate band used after enough feedback exists.
    pub target_solved_rate: TargetSolvedRateBand,
    /// Number of non-improving attempts before stagnation grows size/budget.
    pub grow_after_non_improving: u64,
    /// Iterations remaining at or below this count are budget constrained.
    pub budget_pressure_remaining_iterations: u64,
    /// Maximum deterministic repair-budget bump.
    pub max_repair_budget_bump: u32,
}

impl NeighborhoodSizePolicy {
    /// Creates an opinionated deterministic default.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self {
            min_entities: 1,
            max_entities: 64,
            initial_entities: 4,
            growth_step: 2,
            shrink_step: 1,
            target_solved_rate: TargetSolvedRateBand::robust_default(),
            grow_after_non_improving: 3,
            budget_pressure_remaining_iterations: 1,
            max_repair_budget_bump: 4,
        }
    }

    pub(super) fn clamp(&self, value: usize) -> usize {
        let min = self.min_entities.min(self.max_entities);
        let max = self.min_entities.max(self.max_entities);
        value.clamp(min, max)
    }
}

impl Default for NeighborhoodSizePolicy {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Coarse intended destructiveness of a destroy step.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum DestroySeverity {
    /// Small, conservative perturbation.
    Light,
    /// Balanced perturbation.
    Medium,
    /// Larger, more disruptive perturbation.
    Heavy,
}

impl DestroySeverity {
    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Heavy => "heavy",
        }
    }

    pub(super) const fn increase(self) -> Self {
        match self {
            Self::Light => Self::Medium,
            Self::Medium | Self::Heavy => Self::Heavy,
        }
    }

    pub(super) const fn decrease(self) -> Self {
        match self {
            Self::Light | Self::Medium => Self::Light,
            Self::Heavy => Self::Medium,
        }
    }
}

/// Direction of a size or severity decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DifficultyDirection {
    /// Increase target size or severity.
    Increase,
    /// Decrease target size or severity.
    Decrease,
    /// Keep target size or severity unchanged.
    Hold,
}

impl DifficultyDirection {
    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Increase => "increase",
            Self::Decrease => "decrease",
            Self::Hold => "hold",
        }
    }
}

/// Policy for destroy severity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DestroySeverityPolicy {
    /// Initial severity bucket.
    pub initial_severity: DestroySeverity,
    /// Minimum severity bucket this controller may request.
    pub min_severity: DestroySeverity,
    /// Maximum severity bucket this controller may request.
    pub max_severity: DestroySeverity,
}

impl DestroySeverityPolicy {
    /// Creates an opinionated deterministic default.
    #[must_use]
    pub const fn robust_default() -> Self {
        Self {
            initial_severity: DestroySeverity::Medium,
            min_severity: DestroySeverity::Light,
            max_severity: DestroySeverity::Heavy,
        }
    }

    pub(super) fn initial(self) -> DestroySeverity {
        self.clamp(self.initial_severity)
    }

    pub(super) fn adjust(
        self,
        current: DestroySeverity,
        direction: DifficultyDirection,
    ) -> DestroySeverity {
        let bounded_current = self.clamp(current);
        let requested = match direction {
            DifficultyDirection::Increase => bounded_current.increase(),
            DifficultyDirection::Decrease => bounded_current.decrease(),
            DifficultyDirection::Hold => bounded_current,
        };
        self.clamp(requested)
    }

    fn clamp(self, severity: DestroySeverity) -> DestroySeverity {
        let min = self.min_severity.min(self.max_severity);
        let max = self.min_severity.max(self.max_severity);
        severity.clamp(min, max)
    }
}

impl Default for DestroySeverityPolicy {
    fn default() -> Self {
        Self::robust_default()
    }
}

/// Machine-readable reason for a size/severity adjustment.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum DifficultyAdjustmentReason {
    /// Repair was infeasible.
    Infeasible,
    /// Repair was stale or rejected by memory.
    Stale,
    /// Repaired candidate was rejected.
    Rejected,
    /// Search has not improved for long enough.
    Stagnant,
    /// Neighborhood appears too small for the failure explanation.
    TooSmall,
    /// Repairs are solved above the target-rate band.
    TooEasy,
    /// Repairs timeout or fail too often.
    TooSlow,
    /// Accepted or evaluated repair was too disruptive.
    TooDestructive,
    /// Remaining deterministic iteration budget is low.
    BudgetConstrained,
    /// Solved rate fell below the target band.
    SolvedRateTooLow,
    /// Solved rate exceeded the target band.
    SolvedRateTooHigh,
}

/// Priority class used to combine difficulty-adjustment reasons.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum DifficultyAdjustmentPriority {
    /// Runtime or destructiveness pressure should shrink immediately.
    ImmediateDecrease,
    /// Signals that the neighborhood was too narrow should grow next.
    Increase,
    /// Aggregate budget or solved-rate pressure should shrink if no growth
    /// reason is present.
    BudgetDecrease,
}

impl DifficultyAdjustmentPriority {
    /// Direction requested by this priority class.
    #[must_use]
    pub const fn direction(self) -> DifficultyDirection {
        match self {
            Self::ImmediateDecrease | Self::BudgetDecrease => DifficultyDirection::Decrease,
            Self::Increase => DifficultyDirection::Increase,
        }
    }

    /// Lower values win when multiple reason classes conflict.
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::ImmediateDecrease => 0,
            Self::Increase => 1,
            Self::BudgetDecrease => 2,
        }
    }
}

impl DifficultyAdjustmentReason {
    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Infeasible => "infeasible",
            Self::Stale => "stale",
            Self::Rejected => "rejected",
            Self::Stagnant => "stagnant",
            Self::TooSmall => "too-small",
            Self::TooEasy => "too-easy",
            Self::TooSlow => "too-slow",
            Self::TooDestructive => "too-destructive",
            Self::BudgetConstrained => "budget-constrained",
            Self::SolvedRateTooLow => "solved-rate-too-low",
            Self::SolvedRateTooHigh => "solved-rate-too-high",
        }
    }

    /// Exhaustive policy class used by the difficulty controller.
    #[must_use]
    pub const fn priority(self) -> DifficultyAdjustmentPriority {
        match self {
            Self::TooSlow | Self::TooDestructive => DifficultyAdjustmentPriority::ImmediateDecrease,
            Self::Infeasible
            | Self::Stale
            | Self::Rejected
            | Self::Stagnant
            | Self::TooSmall
            | Self::TooEasy
            | Self::SolvedRateTooHigh => DifficultyAdjustmentPriority::Increase,
            Self::BudgetConstrained | Self::SolvedRateTooLow => {
                DifficultyAdjustmentPriority::BudgetDecrease
            }
        }
    }

    /// Combines already-selected reasons into the controller direction.
    #[must_use]
    pub fn direction_for(reasons: &[Self]) -> DifficultyDirection {
        reasons
            .iter()
            .map(|reason| reason.priority())
            .min_by_key(|priority| priority.rank())
            .map_or(
                DifficultyDirection::Hold,
                DifficultyAdjustmentPriority::direction,
            )
    }
}

/// Stagnation signal derived from neighborhood feedback.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SearchStagnationSignal {
    /// Outcome that drove this signal.
    pub outcome: NeighborhoodOutcomeKind,
    /// Whether the attempt produced a repaired candidate.
    pub solved: bool,
    /// Whether the attempt timed out or produced no usable candidate.
    pub timeout_or_no_candidate: bool,
    /// Number of typed failure facts visible from explanations.
    pub failure_signal_count: usize,
}

/// Rolling deterministic inputs used by the difficulty policy.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodSizeEvidence {
    /// Number of feedback attempts observed.
    pub attempt_count: u64,
    /// Number of attempts that produced a repaired candidate.
    pub solved_count: u64,
    /// Number of timeouts or no-candidate failures.
    pub timeout_or_no_candidate_count: u64,
    /// Number of failure attempts with typed failure signal.
    pub failure_count: u64,
    /// Deterministic elapsed iteration count.
    pub deterministic_iterations: u64,
    /// Consecutive non-improving attempts.
    pub non_improvement_streak: u64,
    /// Current solved rate in per-mille.
    pub solved_rate_per_mille: u16,
    /// Current timeout/no-candidate rate in per-mille.
    pub timeout_or_no_candidate_rate_per_mille: u16,
}

/// Target free-entity count decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SizeDecision {
    /// Previous target free-entity count.
    pub previous_target_free_entities: usize,
    /// New target free-entity count.
    pub target_free_entities: usize,
    /// Direction of the size change.
    pub direction: DifficultyDirection,
    /// Why this decision was made.
    pub reasons: Vec<DifficultyAdjustmentReason>,
}

/// Destroy-severity decision.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SeverityDecision {
    /// Previous severity bucket.
    pub previous_severity: DestroySeverity,
    /// New severity bucket.
    pub severity: DestroySeverity,
    /// Direction of the severity change.
    pub direction: DifficultyDirection,
    /// Why this decision was made.
    pub reasons: Vec<DifficultyAdjustmentReason>,
}

/// Combined deterministic difficulty decision for a neighborhood.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodDifficultyDecision {
    /// Size decision.
    pub size: SizeDecision,
    /// Destroy-severity decision.
    pub severity: SeverityDecision,
    /// Deterministic repair-budget bump requested by stagnation.
    pub repair_budget_bump: u32,
    /// Evidence inputs used to make the decision.
    pub evidence: NeighborhoodSizeEvidence,
    /// Most recent stagnation signal.
    pub signal: Option<SearchStagnationSignal>,
}
