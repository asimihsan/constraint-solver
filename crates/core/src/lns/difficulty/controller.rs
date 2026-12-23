// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Stateful controller for deterministic LNS difficulty decisions.

use serde::{Deserialize, Serialize};

use crate::lns::{NeighborhoodFeedback, NeighborhoodOutcomeKind};

use super::model::{
    DestroySeverity, DestroySeverityPolicy, DifficultyAdjustmentReason, DifficultyDirection,
    NeighborhoodDifficultyDecision, NeighborhoodSizeEvidence, NeighborhoodSizePolicy,
    SearchStagnationSignal, SeverityDecision, SizeDecision,
};

/// Stateful deterministic size/severity controller.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NeighborhoodDifficultyController {
    size_policy: NeighborhoodSizePolicy,
    severity_policy: DestroySeverityPolicy,
    evidence: NeighborhoodSizeEvidence,
    target_free_entities: usize,
    severity: DestroySeverity,
    repair_budget_bump: u32,
    latest_signal: Option<SearchStagnationSignal>,
    latest_decision: Option<NeighborhoodDifficultyDecision>,
}

impl NeighborhoodDifficultyController {
    /// Creates a controller from explicit policies.
    #[must_use]
    pub fn new(
        size_policy: NeighborhoodSizePolicy,
        severity_policy: DestroySeverityPolicy,
    ) -> Self {
        let target_free_entities = size_policy.clamp(size_policy.initial_entities);
        let severity = severity_policy.initial();
        Self {
            size_policy,
            severity_policy,
            evidence: NeighborhoodSizeEvidence::default(),
            target_free_entities,
            severity,
            repair_budget_bump: 0,
            latest_signal: None,
            latest_decision: None,
        }
    }

    /// Creates a controller using opinionated defaults.
    #[must_use]
    pub fn robust_default() -> Self {
        Self::new(
            NeighborhoodSizePolicy::robust_default(),
            DestroySeverityPolicy::robust_default(),
        )
    }

    /// Returns the current decision without consuming new feedback.
    #[must_use]
    pub fn current_decision(&self) -> NeighborhoodDifficultyDecision {
        self.latest_decision.clone().unwrap_or_else(|| {
            self.decision(DecisionUpdate::hold(
                self.target_free_entities,
                self.severity,
            ))
        })
    }

    /// Records feedback and returns the next target size/severity decision.
    #[must_use]
    pub fn record_feedback(
        &mut self,
        feedback: &NeighborhoodFeedback,
    ) -> NeighborhoodDifficultyDecision {
        let signal = SearchStagnationSignal::from_feedback(feedback);
        self.evidence.record(feedback, &signal);
        self.latest_signal = Some(signal.clone());
        let update = self.update_targets(feedback, &signal);
        self.target_free_entities = update.target_free_entities;
        self.severity = update.severity;
        self.update_budget_bump();
        let decision = self.decision(update);
        self.latest_decision = Some(decision.clone());
        decision
    }

    fn update_targets(
        &self,
        feedback: &NeighborhoodFeedback,
        signal: &SearchStagnationSignal,
    ) -> DecisionUpdate {
        let previous_size = self.target_free_entities;
        let previous_severity = self.severity;
        let mut reasons = adjustment_reasons(feedback, signal, &self.evidence, &self.size_policy);
        reasons.sort();
        reasons.dedup();
        let requested_direction = adjustment_direction(reasons.as_slice());
        let requested_free_entities = match requested_direction {
            DifficultyDirection::Increase => {
                previous_size.saturating_add(self.size_policy.growth_step)
            }
            DifficultyDirection::Decrease => {
                previous_size.saturating_sub(self.size_policy.shrink_step)
            }
            DifficultyDirection::Hold => previous_size,
        };
        let target_free_entities = self.size_policy.clamp(requested_free_entities);
        let severity = self
            .severity_policy
            .adjust(previous_severity, requested_direction);
        DecisionUpdate {
            previous_target_free_entities: previous_size,
            target_free_entities,
            previous_severity,
            severity,
            size_direction: direction_from_order(&previous_size, &target_free_entities),
            severity_direction: direction_from_order(&previous_severity, &severity),
            reasons,
        }
    }

    fn update_budget_bump(&mut self) {
        match self.evidence.non_improvement_streak {
            0 => {
                self.repair_budget_bump = 0;
            }
            streak if streak >= self.size_policy.grow_after_non_improving => {
                self.repair_budget_bump = self
                    .repair_budget_bump
                    .saturating_add(1)
                    .min(self.size_policy.max_repair_budget_bump);
            }
            _ => {}
        }
    }

    fn decision(&self, update: DecisionUpdate) -> NeighborhoodDifficultyDecision {
        NeighborhoodDifficultyDecision {
            size: SizeDecision {
                previous_target_free_entities: update.previous_target_free_entities,
                target_free_entities: update.target_free_entities,
                direction: update.size_direction,
                reasons: update.reasons.clone(),
            },
            severity: SeverityDecision {
                previous_severity: update.previous_severity,
                severity: update.severity,
                direction: update.severity_direction,
                reasons: update.reasons,
            },
            repair_budget_bump: self.repair_budget_bump,
            evidence: self.evidence.clone(),
            signal: self.latest_signal.clone(),
        }
    }
}

impl Default for NeighborhoodDifficultyController {
    fn default() -> Self {
        Self::robust_default()
    }
}

impl SearchStagnationSignal {
    /// Derives a stagnation signal from selector feedback.
    #[must_use]
    pub fn from_feedback(feedback: &NeighborhoodFeedback) -> Self {
        Self {
            outcome: feedback.outcome.clone(),
            solved: feedback.outcome.produced_repair_candidate(),
            timeout_or_no_candidate: feedback.outcome.timeout_or_no_candidate(),
            failure_signal_count: failure_signal_count(feedback),
        }
    }
}

impl NeighborhoodSizeEvidence {
    fn record(&mut self, feedback: &NeighborhoodFeedback, signal: &SearchStagnationSignal) {
        self.attempt_count = self.attempt_count.saturating_add(1);
        self.deterministic_iterations = feedback.iteration.saturating_add(1);
        if signal.solved {
            self.solved_count = self.solved_count.saturating_add(1);
        }
        if signal.timeout_or_no_candidate {
            self.timeout_or_no_candidate_count =
                self.timeout_or_no_candidate_count.saturating_add(1);
        }
        if signal.failure_signal_count > 0 {
            self.failure_count = self.failure_count.saturating_add(1);
        }
        if improves(feedback) {
            self.non_improvement_streak = 0;
        } else {
            self.non_improvement_streak = self.non_improvement_streak.saturating_add(1);
        }
        self.solved_rate_per_mille = per_mille(self.solved_count, self.attempt_count);
        self.timeout_or_no_candidate_rate_per_mille =
            per_mille(self.timeout_or_no_candidate_count, self.attempt_count);
    }
}

struct DecisionUpdate {
    previous_target_free_entities: usize,
    target_free_entities: usize,
    previous_severity: DestroySeverity,
    severity: DestroySeverity,
    size_direction: DifficultyDirection,
    severity_direction: DifficultyDirection,
    reasons: Vec<DifficultyAdjustmentReason>,
}

impl DecisionUpdate {
    const fn hold(target_free_entities: usize, severity: DestroySeverity) -> Self {
        Self {
            previous_target_free_entities: target_free_entities,
            target_free_entities,
            previous_severity: severity,
            severity,
            size_direction: DifficultyDirection::Hold,
            severity_direction: DifficultyDirection::Hold,
            reasons: Vec::new(),
        }
    }
}

fn adjustment_reasons(
    feedback: &NeighborhoodFeedback,
    signal: &SearchStagnationSignal,
    evidence: &NeighborhoodSizeEvidence,
    policy: &NeighborhoodSizePolicy,
) -> Vec<DifficultyAdjustmentReason> {
    let mut reasons = base_adjustment_reasons(feedback);
    if evidence.non_improvement_streak >= policy.grow_after_non_improving {
        reasons.push(DifficultyAdjustmentReason::Stagnant);
    }
    if signal.solved && evidence.solved_rate_per_mille > policy.target_solved_rate.max_per_mille {
        reasons.extend([
            DifficultyAdjustmentReason::SolvedRateTooHigh,
            DifficultyAdjustmentReason::TooEasy,
        ]);
    }
    if signal.timeout_or_no_candidate
        && evidence.attempt_count > 1
        && evidence.solved_rate_per_mille < policy.target_solved_rate.min_per_mille
    {
        reasons.push(DifficultyAdjustmentReason::SolvedRateTooLow);
    }
    if feedback.remaining_iterations <= policy.budget_pressure_remaining_iterations {
        reasons.push(DifficultyAdjustmentReason::BudgetConstrained);
    }
    reasons
}

fn base_adjustment_reasons(feedback: &NeighborhoodFeedback) -> Vec<DifficultyAdjustmentReason> {
    match &feedback.outcome {
        NeighborhoodOutcomeKind::Infeasible => {
            let mut reasons = vec![DifficultyAdjustmentReason::Infeasible];
            if feedback.infeasible_core_is_explained() {
                reasons.push(DifficultyAdjustmentReason::TooSmall);
            }
            reasons
        }
        NeighborhoodOutcomeKind::Rejected => vec![DifficultyAdjustmentReason::Rejected],
        NeighborhoodOutcomeKind::RejectedByMemory => vec![DifficultyAdjustmentReason::Stale],
        NeighborhoodOutcomeKind::AcceptedNonImprovement => {
            if feedback
                .score_delta
                .as_ref()
                .is_some_and(crate::ScoreDelta::is_regression)
            {
                vec![DifficultyAdjustmentReason::TooDestructive]
            } else {
                vec![DifficultyAdjustmentReason::Stagnant]
            }
        }
        NeighborhoodOutcomeKind::Timeout
        | NeighborhoodOutcomeKind::Unsupported
        | NeighborhoodOutcomeKind::BuildFailed => vec![DifficultyAdjustmentReason::TooSlow],
        NeighborhoodOutcomeKind::NewBest | NeighborhoodOutcomeKind::AcceptedImprovement => {
            Vec::new()
        }
    }
}

fn adjustment_direction(reasons: &[DifficultyAdjustmentReason]) -> DifficultyDirection {
    DifficultyAdjustmentReason::direction_for(reasons)
}

fn failure_signal_count(feedback: &NeighborhoodFeedback) -> usize {
    feedback
        .failure_explanation
        .as_ref()
        .map_or(0, crate::FailureExplanation::selector_signal_count)
}

const fn improves(feedback: &NeighborhoodFeedback) -> bool {
    feedback.outcome.improves_current_score()
}

fn direction_from_order<T: Ord>(previous: &T, next: &T) -> DifficultyDirection {
    match next.cmp(previous) {
        std::cmp::Ordering::Greater => DifficultyDirection::Increase,
        std::cmp::Ordering::Less => DifficultyDirection::Decrease,
        std::cmp::Ordering::Equal => DifficultyDirection::Hold,
    }
}

#[expect(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    reason = "per-mille evidence is intentionally deterministic integer data"
)]
fn per_mille(part: u64, whole: u64) -> u16 {
    if whole == 0 {
        return 0;
    }
    let value = part.saturating_mul(1000) / whole;
    u16::try_from(value.min(1000)).unwrap_or(1000)
}
