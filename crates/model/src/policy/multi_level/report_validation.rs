// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Event-local validation for serialized multi-level acceptance decisions.

use std::cmp::Ordering;

use thiserror::Error;

use crate::{
    AcceptanceOutcome, AcceptancePolicyName, AcceptancePolicyParameters, AcceptanceReason,
    AcceptanceScoreRole, EvaluationStatus, MultiLevelAcceptanceFailure,
};

use super::{
    MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION, MultiLevelAcceptanceReport,
    thresholds::checked_deterioration,
};

#[cfg(test)]
#[path = "report_validation/tests.rs"]
mod tests;

/// Closed field vocabulary for malformed acceptance-report evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MultiLevelAcceptanceReportField {
    /// Serialized report schema version.
    SchemaVersion,
    /// Policy and parameter variants.
    PolicyParameters,
    /// Late-policy history coordinates.
    LateParameters,
    /// Current, candidate, and best score schemas.
    ScoreSchemas,
    /// Model-feasibility status carried by scores.
    ScoreStatus,
    /// Checked per-level deterioration vector.
    Deterioration,
    /// Outcome and reason pair.
    Decision,
    /// Typed policy failure.
    Failure,
}

/// Event-local semantic validation failure for an acceptance report.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum MultiLevelAcceptanceReportValidationError {
    /// Serialized schema version is invalid.
    #[error("multi-level acceptance report has invalid schema version")]
    SchemaVersion,
    /// Policy and parameter variants disagree.
    #[error("multi-level acceptance report has invalid policy parameters")]
    PolicyParameters,
    /// Late-policy coordinates are invalid.
    #[error("multi-level acceptance report has invalid late parameters")]
    LateParameters,
    /// Score schemas are invalid.
    #[error("multi-level acceptance report has invalid score schemas")]
    ScoreSchemas,
    /// Score status is invalid.
    #[error("multi-level acceptance report has invalid score status")]
    ScoreStatus,
    /// Deterioration is invalid.
    #[error("multi-level acceptance report has invalid deterioration")]
    Deterioration,
    /// Decision outcome or reason is invalid.
    #[error("multi-level acceptance report has invalid decision")]
    Decision,
    /// Typed failure is invalid.
    #[error("multi-level acceptance report has invalid failure")]
    Failure,
}

impl MultiLevelAcceptanceReportValidationError {
    const fn invalid(field: MultiLevelAcceptanceReportField) -> Self {
        match field {
            MultiLevelAcceptanceReportField::SchemaVersion => Self::SchemaVersion,
            MultiLevelAcceptanceReportField::PolicyParameters => Self::PolicyParameters,
            MultiLevelAcceptanceReportField::LateParameters => Self::LateParameters,
            MultiLevelAcceptanceReportField::ScoreSchemas => Self::ScoreSchemas,
            MultiLevelAcceptanceReportField::ScoreStatus => Self::ScoreStatus,
            MultiLevelAcceptanceReportField::Deterioration => Self::Deterioration,
            MultiLevelAcceptanceReportField::Decision => Self::Decision,
            MultiLevelAcceptanceReportField::Failure => Self::Failure,
        }
    }

    /// Returns the closed invalid-evidence field.
    pub const fn field(&self) -> MultiLevelAcceptanceReportField {
        match self {
            Self::SchemaVersion => MultiLevelAcceptanceReportField::SchemaVersion,
            Self::PolicyParameters => MultiLevelAcceptanceReportField::PolicyParameters,
            Self::LateParameters => MultiLevelAcceptanceReportField::LateParameters,
            Self::ScoreSchemas => MultiLevelAcceptanceReportField::ScoreSchemas,
            Self::ScoreStatus => MultiLevelAcceptanceReportField::ScoreStatus,
            Self::Deterioration => MultiLevelAcceptanceReportField::Deterioration,
            Self::Decision => MultiLevelAcceptanceReportField::Decision,
            Self::Failure => MultiLevelAcceptanceReportField::Failure,
        }
    }
}

#[expect(
    clippy::multiple_inherent_impl,
    reason = "validation is isolated from the serialized plain-data model"
)]
impl MultiLevelAcceptanceReport {
    /// Validates semantic consistency decidable from one serialized report.
    ///
    /// Stateful late-history contents and configured deterioration thresholds are intentionally absent
    /// from the report, so this proves their visible shape rather than recomputing those hidden values.
    pub fn validate(&self) -> Result<(), MultiLevelAcceptanceReportValidationError> {
        self.validate_header()?;
        self.validate_score_schemas()?;
        self.validate_deterioration()?;
        self.failure.as_ref().map_or_else(
            || self.validate_decision(),
            |failure| self.validate_failure(failure),
        )
    }

    const fn validate_header(&self) -> Result<(), MultiLevelAcceptanceReportValidationError> {
        if self.schema_version != MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION {
            return Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::SchemaVersion,
            ));
        }
        let parameters_match = matches!(
            (self.policy, self.parameters),
            (
                AcceptancePolicyName::Greedy,
                AcceptancePolicyParameters::Greedy
            ) | (
                AcceptancePolicyName::NotWorse,
                AcceptancePolicyParameters::NotWorse
            ) | (
                AcceptancePolicyName::Late,
                AcceptancePolicyParameters::Late { .. }
            )
        );
        if !parameters_match {
            return Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::PolicyParameters,
            ));
        }
        if let AcceptancePolicyParameters::Late {
            history_len,
            threshold_index,
        } = self.parameters
            && (history_len == 0 || threshold_index >= history_len)
        {
            return Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::LateParameters,
            ));
        }
        Ok(())
    }

    fn validate_score_schemas(&self) -> Result<(), MultiLevelAcceptanceReportValidationError> {
        let current = self.current.score.schema().identity();
        let candidate = self.candidate.score.schema().identity();
        let best = self.best.score.schema().identity();
        let valid = match self.failure.as_ref() {
            Some(MultiLevelAcceptanceFailure::SchemaMismatch {
                role,
                expected,
                actual,
            }) => match role {
                AcceptanceScoreRole::Current => {
                    actual == current
                        && expected != actual
                        && candidate == expected
                        && best == expected
                }
                AcceptanceScoreRole::Candidate => {
                    expected == current
                        && actual == candidate
                        && actual != expected
                        && best == current
                }
                AcceptanceScoreRole::Best => {
                    expected == current
                        && actual == best
                        && actual != expected
                        && candidate == current
                }
                AcceptanceScoreRole::LateThreshold => {
                    self.policy == AcceptancePolicyName::Late
                        && expected == current
                        && actual != expected
                        && candidate == current
                        && best == current
                }
                AcceptanceScoreRole::Initial => false,
            },
            _ => current == candidate && current == best,
        };
        if valid {
            Ok(())
        } else {
            Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::ScoreSchemas,
            ))
        }
    }

    fn validate_deterioration(&self) -> Result<(), MultiLevelAcceptanceReportValidationError> {
        let Some(recorded) = self.deterioration.as_ref() else {
            return Ok(());
        };
        let exact = checked_deterioration(&self.candidate.score, &self.current.score).map_err(
            |_error| {
                MultiLevelAcceptanceReportValidationError::invalid(
                    MultiLevelAcceptanceReportField::Deterioration,
                )
            },
        )?;
        if &exact == recorded && self.failure.is_none() {
            Ok(())
        } else {
            Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::Deterioration,
            ))
        }
    }

    fn validate_failure(
        &self,
        failure: &MultiLevelAcceptanceFailure,
    ) -> Result<(), MultiLevelAcceptanceReportValidationError> {
        if self.outcome != AcceptanceOutcome::Rejected || self.deterioration.is_some() {
            return Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::Failure,
            ));
        }
        let valid = match failure {
            MultiLevelAcceptanceFailure::InvalidStatus { role, actual } => {
                self.reason == AcceptanceReason::InvalidScoreEvidence
                    && self.invalid_status_matches_precedence(*role, *actual)
            }
            MultiLevelAcceptanceFailure::SchemaMismatch { .. } => {
                self.reason == AcceptanceReason::InvalidScoreEvidence
                    && self.visible_scores_are_model_feasible()
            }
            MultiLevelAcceptanceFailure::ThresholdSchemaMismatch { expected, actual } => {
                self.reason == AcceptanceReason::InvalidScoreEvidence
                    && self.visible_scores_are_model_feasible()
                    && expected == self.current.score.schema().identity()
                    && actual != expected
            }
            MultiLevelAcceptanceFailure::Arithmetic { reference, error } => {
                self.visible_scores_are_model_feasible()
                    && *reference == AcceptanceScoreRole::Current
                    && checked_deterioration(&self.candidate.score, &self.current.score)
                        .is_err_and(|actual| actual == *error)
                    && self.base_rejection_reason() == self.reason
                    && self.base_policy_rejects_current_relation()
            }
            MultiLevelAcceptanceFailure::InvalidObservation { .. } => false,
        };
        if valid {
            Ok(())
        } else {
            Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::Failure,
            ))
        }
    }

    fn validate_decision(&self) -> Result<(), MultiLevelAcceptanceReportValidationError> {
        if [self.current.status, self.candidate.status, self.best.status]
            .into_iter()
            .any(|status| status != EvaluationStatus::ModelFeasible)
        {
            return Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::ScoreStatus,
            ));
        }
        let relation = self
            .candidate
            .score
            .values()
            .cmp(self.current.score.values());
        let valid = if self.deterioration.is_some() {
            self.threshold_decision_is_valid(relation)
        } else {
            self.base_decision_is_valid(relation)
        };
        if valid {
            Ok(())
        } else {
            Err(MultiLevelAcceptanceReportValidationError::invalid(
                MultiLevelAcceptanceReportField::Decision,
            ))
        }
    }

    const fn base_decision_is_valid(&self, relation: Ordering) -> bool {
        match (self.policy, relation, self.outcome, self.reason) {
            (
                _,
                Ordering::Less,
                AcceptanceOutcome::AcceptedImprovement,
                AcceptanceReason::ImprovesCurrent,
            )
            | (
                AcceptancePolicyName::Greedy,
                Ordering::Equal | Ordering::Greater,
                AcceptanceOutcome::Rejected,
                AcceptanceReason::NotStrictlyBetterThanCurrent,
            )
            | (
                AcceptancePolicyName::NotWorse,
                Ordering::Equal,
                AcceptanceOutcome::AcceptedNonImprovement,
                AcceptanceReason::EqualsCurrent,
            )
            | (
                AcceptancePolicyName::NotWorse,
                Ordering::Greater,
                AcceptanceOutcome::Rejected,
                AcceptanceReason::StrictlyWorseThanCurrent,
            ) => true,
            (AcceptancePolicyName::Late, Ordering::Equal | Ordering::Greater, outcome, reason) => {
                matches!(
                    (outcome, reason),
                    (
                        AcceptanceOutcome::AcceptedNonImprovement,
                        AcceptanceReason::NoWorseThanLateThreshold
                    ) | (
                        AcceptanceOutcome::Rejected,
                        AcceptanceReason::NotStrictlyBetterThanCurrentAndWorseThanLateThreshold
                    )
                )
            }
            _ => false,
        }
    }

    fn threshold_decision_is_valid(&self, relation: Ordering) -> bool {
        let threshold_accept = matches!(
            (self.outcome, self.reason),
            (
                AcceptanceOutcome::AcceptedNonImprovement,
                AcceptanceReason::WithinPerLevelThresholds
            )
        );
        self.base_policy_rejects_relation(relation)
            && (threshold_accept
                || self.base_rejection_reason() == self.reason
                    && self.outcome == AcceptanceOutcome::Rejected)
    }

    fn base_policy_rejects_current_relation(&self) -> bool {
        self.base_policy_rejects_relation(
            self.candidate
                .score
                .values()
                .cmp(self.current.score.values()),
        )
    }

    const fn base_policy_rejects_relation(&self, relation: Ordering) -> bool {
        match self.policy {
            AcceptancePolicyName::Greedy | AcceptancePolicyName::Late => {
                !matches!(relation, Ordering::Less)
            }
            AcceptancePolicyName::NotWorse => matches!(relation, Ordering::Greater),
        }
    }

    const fn base_rejection_reason(&self) -> AcceptanceReason {
        match self.policy {
            AcceptancePolicyName::Greedy => AcceptanceReason::NotStrictlyBetterThanCurrent,
            AcceptancePolicyName::NotWorse => AcceptanceReason::StrictlyWorseThanCurrent,
            AcceptancePolicyName::Late => {
                AcceptanceReason::NotStrictlyBetterThanCurrentAndWorseThanLateThreshold
            }
        }
    }

    fn visible_scores_are_model_feasible(&self) -> bool {
        [self.current.status, self.candidate.status, self.best.status]
            .into_iter()
            .all(|status| status == EvaluationStatus::ModelFeasible)
    }

    fn invalid_status_matches_precedence(
        &self,
        role: AcceptanceScoreRole,
        actual: EvaluationStatus,
    ) -> bool {
        if actual == EvaluationStatus::ModelFeasible {
            return false;
        }
        match role {
            AcceptanceScoreRole::Current => self.current.status == actual,
            AcceptanceScoreRole::Candidate => {
                self.current.status == EvaluationStatus::ModelFeasible
                    && self.candidate.status == actual
            }
            AcceptanceScoreRole::Best => {
                self.current.status == EvaluationStatus::ModelFeasible
                    && self.candidate.status == EvaluationStatus::ModelFeasible
                    && self.best.status == actual
            }
            AcceptanceScoreRole::LateThreshold => {
                self.policy == AcceptancePolicyName::Late
                    && self.visible_scores_are_model_feasible()
            }
            AcceptanceScoreRole::Initial => false,
        }
    }
}
