// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Multi-level acceptance policies and typed rejection evidence.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use thiserror::Error;

use crate::{
    EvaluatedScore, EvaluationStatus, ScoreArithmeticError, ScoreSchema, ScoreSchemaIdentity,
};

use super::{
    AcceptanceOutcome, AcceptancePolicyName, AcceptancePolicyParameters, AcceptanceReason,
};

mod evidence;
mod report;
mod report_validation;
mod thresholds;

pub use evidence::AcceptanceObservationError;
use evidence::invalid_observation;
pub use report::{MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION, MultiLevelAcceptanceReport};
pub use report_validation::{
    MultiLevelAcceptanceReportField, MultiLevelAcceptanceReportValidationError,
};
use thresholds::checked_deterioration;
pub use thresholds::{MultiLevelAcceptanceThresholds, ThresholdConfigError};

/// Multi-level policy configuration.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum MultiLevelAcceptancePolicyConfig {
    /// Accept only strict lexicographic improvements.
    #[default]
    Greedy,
    /// Accept strict improvements and equal score values.
    NotWorse,
    /// Accept improvements or candidates no worse than the current history slot.
    Late {
        /// Requested history length; zero is normalized to one.
        history_len: usize,
    },
}

impl MultiLevelAcceptancePolicyConfig {
    /// Creates greedy configuration.
    pub const fn greedy() -> Self {
        Self::Greedy
    }

    /// Creates not-worse configuration.
    pub const fn not_worse() -> Self {
        Self::NotWorse
    }

    /// Creates late-acceptance configuration.
    pub const fn late(history_len: usize) -> Self {
        Self::Late { history_len }
    }

    /// Creates validated policy state from a model-feasible initial score.
    pub fn state(
        &self,
        initial: &EvaluatedScore,
    ) -> Result<MultiLevelAcceptancePolicyState, MultiLevelAcceptanceFailure> {
        validate_status(initial, AcceptanceScoreRole::Initial)?;
        Ok(MultiLevelAcceptancePolicyState::new(self.clone(), initial))
    }
}

/// Semantic role of a score at an acceptance boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptanceScoreRole {
    /// Initial score used to create policy state.
    Initial,
    /// Current accepted state and threshold-delta reference.
    Current,
    /// Proposed candidate state.
    Candidate,
    /// Best-known state carried in decision evidence.
    Best,
    /// Full score stored in the active late-history slot.
    LateThreshold,
}

/// Typed reason policy comparison could not safely proceed.
#[derive(Clone, Debug, Eq, Error, PartialEq, Serialize, Deserialize)]
pub enum MultiLevelAcceptanceFailure {
    /// A required score is not model-feasible.
    #[error("{role:?} score has status {actual:?}; expected model-feasible")]
    InvalidStatus {
        /// Invalid score role.
        role: AcceptanceScoreRole,
        /// Actual status.
        actual: EvaluationStatus,
    },
    /// A score schema differs from the state schema.
    #[error("{role:?} score schema does not match acceptance state schema")]
    SchemaMismatch {
        /// Mismatched score role.
        role: AcceptanceScoreRole,
        /// Expected schema identity.
        expected: ScoreSchemaIdentity,
        /// Actual schema identity.
        actual: ScoreSchemaIdentity,
    },
    /// Checked deterioration arithmetic failed.
    #[error("acceptance arithmetic failed against {reference:?}: {error}")]
    Arithmetic {
        /// Named arithmetic reference.
        reference: AcceptanceScoreRole,
        /// Checked score arithmetic failure.
        error: ScoreArithmeticError,
    },
    /// Threshold schema differs from the acceptance state schema.
    #[error("threshold schema does not match acceptance state schema")]
    ThresholdSchemaMismatch {
        /// Expected schema identity.
        expected: ScoreSchemaIdentity,
        /// Actual schema identity.
        actual: ScoreSchemaIdentity,
    },
    /// An observed report does not belong to the current policy-state transition.
    #[error("invalid acceptance observation: {reason:?}")]
    InvalidObservation {
        /// Failed observation invariant.
        reason: AcceptanceObservationError,
    },
}

/// Mutable multi-level acceptance state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultiLevelAcceptancePolicyState {
    config: MultiLevelAcceptancePolicyConfig,
    schema: ScoreSchema,
    history: Vec<EvaluatedScore>,
    current: EvaluatedScore,
    cursor: usize,
}

impl MultiLevelAcceptancePolicyState {
    fn new(config: MultiLevelAcceptancePolicyConfig, initial: &EvaluatedScore) -> Self {
        let history = match config {
            MultiLevelAcceptancePolicyConfig::Greedy
            | MultiLevelAcceptancePolicyConfig::NotWorse => Vec::new(),
            MultiLevelAcceptancePolicyConfig::Late { history_len } => {
                vec![initial.clone(); effective_history_len(history_len)]
            }
        };
        Self {
            config,
            schema: initial.score.schema().clone(),
            history,
            current: initial.clone(),
            cursor: 0,
        }
    }

    /// Synchronizes the current/reference score after an authoritative external restore.
    ///
    /// Late-history entries and the active cursor are deliberately retained: a restart changes
    /// where proposal generation continues, not the accepted history used by the policy.
    pub fn synchronize_current(
        &mut self,
        restored: &EvaluatedScore,
    ) -> Result<(), MultiLevelAcceptanceFailure> {
        validate_status(restored, AcceptanceScoreRole::Current)?;
        if restored.score.schema() != &self.schema {
            return Err(MultiLevelAcceptanceFailure::SchemaMismatch {
                role: AcceptanceScoreRole::Current,
                expected: self.schema.identity().clone(),
                actual: restored.score.schema().identity().clone(),
            });
        }
        if self.current != *restored {
            self.current.clone_from(restored);
        }
        Ok(())
    }

    /// Decides with lexicographic policy comparison after validating every score role.
    pub fn decide(
        &self,
        current: &EvaluatedScore,
        candidate: &EvaluatedScore,
        best: &EvaluatedScore,
    ) -> MultiLevelAcceptanceReport {
        if let Some(failure) = self.validate_decision_scores(current, candidate, best) {
            return self.rejected_report(current, candidate, best, failure);
        }
        match self.config {
            MultiLevelAcceptancePolicyConfig::Greedy => {
                self.greedy_report(current, candidate, best)
            }
            MultiLevelAcceptancePolicyConfig::NotWorse => {
                self.not_worse_report(current, candidate, best)
            }
            MultiLevelAcceptancePolicyConfig::Late { .. } => {
                self.late_report(current, candidate, best)
            }
        }
    }

    /// Applies complete per-level deterioration limits only after base-policy rejection.
    pub fn decide_with_thresholds(
        &self,
        current: &EvaluatedScore,
        candidate: &EvaluatedScore,
        best: &EvaluatedScore,
        thresholds: Option<&MultiLevelAcceptanceThresholds>,
    ) -> MultiLevelAcceptanceReport {
        let mut report = self.decide(current, candidate, best);
        let Some(configured_thresholds) = thresholds else {
            return report;
        };
        if report.failure.is_some() {
            return report;
        }
        if configured_thresholds.schema() != &self.schema {
            report.outcome = AcceptanceOutcome::Rejected;
            report.reason = AcceptanceReason::InvalidScoreEvidence;
            report.failure = Some(MultiLevelAcceptanceFailure::ThresholdSchemaMismatch {
                expected: self.schema.identity().clone(),
                actual: configured_thresholds.schema().identity().clone(),
            });
            return report;
        }
        if report.accepted() {
            return report;
        }
        let deterioration = match checked_deterioration(&candidate.score, &current.score) {
            Ok(deterioration) => deterioration,
            Err(error) => {
                report.failure = Some(MultiLevelAcceptanceFailure::Arithmetic {
                    reference: AcceptanceScoreRole::Current,
                    error,
                });
                return report;
            }
        };
        if configured_thresholds.accepts(&deterioration) {
            report.outcome = AcceptanceOutcome::AcceptedNonImprovement;
            report.reason = AcceptanceReason::WithinPerLevelThresholds;
        }
        report.deterioration = Some(deterioration);
        report
    }

    /// Updates late history after the caller applies an accepted decision.
    pub fn observe(
        &mut self,
        report: &MultiLevelAcceptanceReport,
    ) -> Result<(), MultiLevelAcceptanceFailure> {
        if !report.accepted()
            || !matches!(self.config, MultiLevelAcceptancePolicyConfig::Late { .. })
        {
            return Ok(());
        }
        if report.policy != self.policy_name() {
            return Err(invalid_observation(
                AcceptanceObservationError::PolicyMismatch,
            ));
        }
        if report.parameters != self.parameters() {
            return Err(invalid_observation(
                AcceptanceObservationError::ParametersMismatch,
            ));
        }
        if report.failure.is_some() {
            return Err(invalid_observation(
                AcceptanceObservationError::ContainsFailure,
            ));
        }
        if report.current != self.current {
            return Err(invalid_observation(
                AcceptanceObservationError::StaleCurrent,
            ));
        }
        for (score, role) in [
            (&report.current, AcceptanceScoreRole::Current),
            (&report.candidate, AcceptanceScoreRole::Candidate),
            (&report.best, AcceptanceScoreRole::Best),
        ] {
            validate_status(score, role)?;
            if score.score.schema() != &self.schema {
                return Err(MultiLevelAcceptanceFailure::SchemaMismatch {
                    role,
                    expected: self.schema.identity().clone(),
                    actual: score.score.schema().identity().clone(),
                });
            }
        }
        self.history[self.cursor] = report.candidate.clone();
        self.current = report.candidate.clone();
        self.cursor = self.cursor.saturating_add(1);
        if self.cursor >= self.history.len() {
            self.cursor = 0;
        }
        Ok(())
    }

    fn validate_decision_scores(
        &self,
        current: &EvaluatedScore,
        candidate: &EvaluatedScore,
        best: &EvaluatedScore,
    ) -> Option<MultiLevelAcceptanceFailure> {
        for (score, role) in [
            (current, AcceptanceScoreRole::Current),
            (candidate, AcceptanceScoreRole::Candidate),
            (best, AcceptanceScoreRole::Best),
        ] {
            if let Err(failure) = validate_status(score, role) {
                return Some(failure);
            }
            if score.score.schema() != &self.schema {
                return Some(MultiLevelAcceptanceFailure::SchemaMismatch {
                    role,
                    expected: self.schema.identity().clone(),
                    actual: score.score.schema().identity().clone(),
                });
            }
        }
        None
    }

    fn greedy_report(
        &self,
        current: &EvaluatedScore,
        candidate: &EvaluatedScore,
        best: &EvaluatedScore,
    ) -> MultiLevelAcceptanceReport {
        let comparison = candidate.score.values().cmp(current.score.values());
        let (outcome, reason) = if comparison == Ordering::Less {
            (
                AcceptanceOutcome::AcceptedImprovement,
                AcceptanceReason::ImprovesCurrent,
            )
        } else {
            (
                AcceptanceOutcome::Rejected,
                AcceptanceReason::NotStrictlyBetterThanCurrent,
            )
        };
        self.report(current, candidate, best, outcome, reason)
    }

    fn not_worse_report(
        &self,
        current: &EvaluatedScore,
        candidate: &EvaluatedScore,
        best: &EvaluatedScore,
    ) -> MultiLevelAcceptanceReport {
        let comparison = candidate.score.values().cmp(current.score.values());
        let (outcome, reason) = match comparison {
            Ordering::Less => (
                AcceptanceOutcome::AcceptedImprovement,
                AcceptanceReason::ImprovesCurrent,
            ),
            Ordering::Equal => (
                AcceptanceOutcome::AcceptedNonImprovement,
                AcceptanceReason::EqualsCurrent,
            ),
            Ordering::Greater => (
                AcceptanceOutcome::Rejected,
                AcceptanceReason::StrictlyWorseThanCurrent,
            ),
        };
        self.report(current, candidate, best, outcome, reason)
    }

    fn late_report(
        &self,
        current: &EvaluatedScore,
        candidate: &EvaluatedScore,
        best: &EvaluatedScore,
    ) -> MultiLevelAcceptanceReport {
        let threshold = &self.history[self.cursor];
        if let Err(failure) = validate_status(threshold, AcceptanceScoreRole::LateThreshold) {
            return self.rejected_report(current, candidate, best, failure);
        }
        if threshold.score.schema() != &self.schema {
            return self.rejected_report(
                current,
                candidate,
                best,
                MultiLevelAcceptanceFailure::SchemaMismatch {
                    role: AcceptanceScoreRole::LateThreshold,
                    expected: self.schema.identity().clone(),
                    actual: threshold.score.schema().identity().clone(),
                },
            );
        }
        let current_comparison = candidate.score.values().cmp(current.score.values());
        let threshold_comparison = candidate.score.values().cmp(threshold.score.values());
        let (outcome, reason) = if current_comparison == Ordering::Less {
            (
                AcceptanceOutcome::AcceptedImprovement,
                AcceptanceReason::ImprovesCurrent,
            )
        } else if threshold_comparison != Ordering::Greater {
            (
                AcceptanceOutcome::AcceptedNonImprovement,
                AcceptanceReason::NoWorseThanLateThreshold,
            )
        } else {
            (
                AcceptanceOutcome::Rejected,
                AcceptanceReason::NotStrictlyBetterThanCurrentAndWorseThanLateThreshold,
            )
        };
        self.report(current, candidate, best, outcome, reason)
    }

    fn report(
        &self,
        current: &EvaluatedScore,
        candidate: &EvaluatedScore,
        best: &EvaluatedScore,
        outcome: AcceptanceOutcome,
        reason: AcceptanceReason,
    ) -> MultiLevelAcceptanceReport {
        MultiLevelAcceptanceReport {
            schema_version: MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION,
            policy: self.policy_name(),
            parameters: self.parameters(),
            current: current.clone(),
            candidate: candidate.clone(),
            best: best.clone(),
            outcome,
            reason,
            deterioration: None,
            failure: None,
        }
    }

    fn rejected_report(
        &self,
        current: &EvaluatedScore,
        candidate: &EvaluatedScore,
        best: &EvaluatedScore,
        failure: MultiLevelAcceptanceFailure,
    ) -> MultiLevelAcceptanceReport {
        let mut report = self.report(
            current,
            candidate,
            best,
            AcceptanceOutcome::Rejected,
            AcceptanceReason::InvalidScoreEvidence,
        );
        report.failure = Some(failure);
        report
    }

    const fn policy_name(&self) -> AcceptancePolicyName {
        match self.config {
            MultiLevelAcceptancePolicyConfig::Greedy => AcceptancePolicyName::Greedy,
            MultiLevelAcceptancePolicyConfig::NotWorse => AcceptancePolicyName::NotWorse,
            MultiLevelAcceptancePolicyConfig::Late { .. } => AcceptancePolicyName::Late,
        }
    }

    const fn parameters(&self) -> AcceptancePolicyParameters {
        match self.config {
            MultiLevelAcceptancePolicyConfig::Greedy => AcceptancePolicyParameters::Greedy,
            MultiLevelAcceptancePolicyConfig::NotWorse => AcceptancePolicyParameters::NotWorse,
            MultiLevelAcceptancePolicyConfig::Late { .. } => AcceptancePolicyParameters::Late {
                history_len: self.history.len(),
                threshold_index: self.cursor,
            },
        }
    }
}

fn validate_status(
    score: &EvaluatedScore,
    role: AcceptanceScoreRole,
) -> Result<(), MultiLevelAcceptanceFailure> {
    if score.status == EvaluationStatus::ModelFeasible {
        Ok(())
    } else {
        Err(MultiLevelAcceptanceFailure::InvalidStatus {
            role,
            actual: score.status,
        })
    }
}

const fn effective_history_len(history_len: usize) -> usize {
    if history_len == 0 { 1 } else { history_len }
}
