// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Reusable event-local validation for LNS memory evidence.

use thiserror::Error;

use crate::{EvaluatedScore, StateFingerprint, TabuKey};

use super::LnsMemoryReport;

#[cfg(test)]
#[path = "memory_validation/tests.rs"]
mod tests;

/// Score role repeated by memory evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum LnsMemoryScoreRole {
    /// Current/reference score before candidate application.
    Current,
    /// Realized candidate score.
    Candidate,
    /// Best-so-far score at the memory decision.
    Best,
}

/// Closed field vocabulary for malformed memory evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LnsMemoryReportField {
    /// The report carries no evidence.
    Empty,
    /// Pre-application fingerprint.
    PreFingerprint,
    /// Post-application fingerprint.
    PostFingerprint,
    /// Repeat-memory window.
    RepeatWindow,
    /// Repeat-memory candidate fingerprint.
    RepeatFingerprint,
    /// Repeat-memory prior occurrence.
    RepeatPreviousIteration,
    /// A repeated score role.
    RepeatScore(LnsMemoryScoreRole),
    /// Tabu tenure.
    TabuTenure,
    /// Supplied tabu keys.
    TabuKeys,
    /// Active tabu-hit projection.
    TabuHitKeys,
    /// Aspiration/rejection decision.
    TabuDecision,
}

/// Event-local semantic validation failure for memory evidence.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum LnsMemoryReportValidationError {
    /// The report carries no evidence.
    #[error("LNS memory report is empty")]
    Empty,
    /// Pre-application fingerprint is invalid.
    #[error("LNS memory report has invalid pre fingerprint")]
    PreFingerprint,
    /// Post-application fingerprint is invalid.
    #[error("LNS memory report has invalid post fingerprint")]
    PostFingerprint,
    /// Repeat window is invalid.
    #[error("LNS memory report has invalid repeat window")]
    RepeatWindow,
    /// Repeat fingerprint is invalid.
    #[error("LNS memory report has invalid repeat fingerprint")]
    RepeatFingerprint,
    /// Repeat prior occurrence is invalid.
    #[error("LNS memory report has invalid repeat previous iteration")]
    RepeatPreviousIteration,
    /// Repeated score is invalid.
    #[error("LNS memory report has invalid repeated {0:?} score")]
    RepeatScore(LnsMemoryScoreRole),
    /// Tabu tenure is invalid.
    #[error("LNS memory report has invalid tabu tenure")]
    TabuTenure,
    /// Supplied tabu keys are invalid.
    #[error("LNS memory report has invalid tabu keys")]
    TabuKeys,
    /// Active tabu hits are invalid.
    #[error("LNS memory report has invalid tabu hit keys")]
    TabuHitKeys,
    /// Tabu decision is invalid.
    #[error("LNS memory report has invalid tabu decision")]
    TabuDecision,
}

impl LnsMemoryReportValidationError {
    const fn invalid(field: LnsMemoryReportField) -> Self {
        match field {
            LnsMemoryReportField::Empty => Self::Empty,
            LnsMemoryReportField::PreFingerprint => Self::PreFingerprint,
            LnsMemoryReportField::PostFingerprint => Self::PostFingerprint,
            LnsMemoryReportField::RepeatWindow => Self::RepeatWindow,
            LnsMemoryReportField::RepeatFingerprint => Self::RepeatFingerprint,
            LnsMemoryReportField::RepeatPreviousIteration => Self::RepeatPreviousIteration,
            LnsMemoryReportField::RepeatScore(role) => Self::RepeatScore(role),
            LnsMemoryReportField::TabuTenure => Self::TabuTenure,
            LnsMemoryReportField::TabuKeys => Self::TabuKeys,
            LnsMemoryReportField::TabuHitKeys => Self::TabuHitKeys,
            LnsMemoryReportField::TabuDecision => Self::TabuDecision,
        }
    }

    /// Returns the closed invalid-evidence field.
    pub const fn field(&self) -> LnsMemoryReportField {
        match self {
            Self::Empty => LnsMemoryReportField::Empty,
            Self::PreFingerprint => LnsMemoryReportField::PreFingerprint,
            Self::PostFingerprint => LnsMemoryReportField::PostFingerprint,
            Self::RepeatWindow => LnsMemoryReportField::RepeatWindow,
            Self::RepeatFingerprint => LnsMemoryReportField::RepeatFingerprint,
            Self::RepeatPreviousIteration => LnsMemoryReportField::RepeatPreviousIteration,
            Self::RepeatScore(role) => LnsMemoryReportField::RepeatScore(*role),
            Self::TabuTenure => LnsMemoryReportField::TabuTenure,
            Self::TabuKeys => LnsMemoryReportField::TabuKeys,
            Self::TabuHitKeys => LnsMemoryReportField::TabuHitKeys,
            Self::TabuDecision => LnsMemoryReportField::TabuDecision,
        }
    }
}

/// Authoritative proposal context used to validate repeated memory evidence.
#[derive(Clone, Copy, Debug, bon::Builder)]
pub struct LnsMemoryValidationContext<'context> {
    /// Fingerprint before trial application.
    #[builder(required)]
    pub pre_fingerprint: Option<&'context StateFingerprint>,
    /// Fingerprint after trial application.
    #[builder(required)]
    pub post_fingerprint: Option<&'context StateFingerprint>,
    /// Current/reference score.
    pub current_score: &'context EvaluatedScore,
    /// Realized candidate score.
    pub candidate_score: &'context EvaluatedScore,
    /// Best-so-far score.
    pub best_score: &'context EvaluatedScore,
}

#[expect(
    clippy::multiple_inherent_impl,
    reason = "validation is isolated from the serialized plain-data model"
)]
impl LnsMemoryReport {
    /// Validates one memory report against its authoritative proposal context.
    pub fn validate_against(
        &self,
        context: LnsMemoryValidationContext<'_>,
    ) -> Result<(), LnsMemoryReportValidationError> {
        if self.is_empty() {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::Empty,
            ));
        }
        validate_fingerprint(
            self.pre_fingerprint.as_ref(),
            LnsMemoryReportField::PreFingerprint,
        )?;
        validate_fingerprint(
            self.post_fingerprint.as_ref(),
            LnsMemoryReportField::PostFingerprint,
        )?;
        if self
            .pre_fingerprint
            .as_ref()
            .is_some_and(|fingerprint| Some(fingerprint) != context.pre_fingerprint)
        {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::PreFingerprint,
            ));
        }
        if self
            .post_fingerprint
            .as_ref()
            .is_some_and(|fingerprint| Some(fingerprint) != context.post_fingerprint)
        {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::PostFingerprint,
            ));
        }
        self.validate_repeat(context)?;
        self.validate_tabu(context)
    }

    fn validate_repeat(
        &self,
        context: LnsMemoryValidationContext<'_>,
    ) -> Result<(), LnsMemoryReportValidationError> {
        let Some(repeat) = self.repeat.as_ref() else {
            return Ok(());
        };
        if repeat.repeat_window == 0 {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::RepeatWindow,
            ));
        }
        validate_fingerprint(
            Some(&repeat.fingerprint),
            LnsMemoryReportField::RepeatFingerprint,
        )?;
        if self.post_fingerprint.as_ref() != Some(&repeat.fingerprint)
            || Some(&repeat.fingerprint) != context.post_fingerprint
        {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::RepeatFingerprint,
            ));
        }
        if !repeat.repeated && repeat.previous_iteration.is_some() {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::RepeatPreviousIteration,
            ));
        }
        for (actual, expected, role) in [
            (
                &repeat.current_score,
                context.current_score,
                LnsMemoryScoreRole::Current,
            ),
            (
                &repeat.candidate_score,
                context.candidate_score,
                LnsMemoryScoreRole::Candidate,
            ),
            (
                &repeat.best_score,
                context.best_score,
                LnsMemoryScoreRole::Best,
            ),
        ] {
            if actual != expected {
                return Err(LnsMemoryReportValidationError::invalid(
                    LnsMemoryReportField::RepeatScore(role),
                ));
            }
        }
        Ok(())
    }

    fn validate_tabu(
        &self,
        context: LnsMemoryValidationContext<'_>,
    ) -> Result<(), LnsMemoryReportValidationError> {
        let Some(tabu) = self.tabu.as_ref() else {
            return Ok(());
        };
        if tabu.tenure == 0 {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::TabuTenure,
            ));
        }
        if tabu.keys.is_empty() || tabu.keys.iter().any(tabu_key_is_empty) {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::TabuKeys,
            ));
        }
        if tabu.hit_keys.iter().any(tabu_key_is_empty)
            || !is_ordered_submultiset(&tabu.keys, &tabu.hit_keys)
        {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::TabuHitKeys,
            ));
        }
        let (aspiration, rejected) = super::memory::tabu_decision(
            !tabu.hit_keys.is_empty(),
            context.candidate_score,
            context.best_score,
        );
        if tabu.aspiration != aspiration || tabu.rejected != rejected {
            return Err(LnsMemoryReportValidationError::invalid(
                LnsMemoryReportField::TabuDecision,
            ));
        }
        Ok(())
    }
}

fn validate_fingerprint(
    fingerprint: Option<&StateFingerprint>,
    field: LnsMemoryReportField,
) -> Result<(), LnsMemoryReportValidationError> {
    if fingerprint.is_some_and(|value| value.as_str().is_empty()) {
        Err(LnsMemoryReportValidationError::invalid(field))
    } else {
        Ok(())
    }
}

fn tabu_key_is_empty(key: &TabuKey) -> bool {
    match key {
        TabuKey::Entity(value) => value.as_str().is_empty(),
        TabuKey::Move(value) => value.as_str().is_empty(),
        TabuKey::Feature(value) => value.as_str().is_empty(),
        TabuKey::Violation(value) => value.as_str().is_empty(),
        TabuKey::State(value) => value.as_str().is_empty(),
    }
}

fn is_ordered_submultiset(keys: &[TabuKey], hits: &[TabuKey]) -> bool {
    let mut candidates = keys.iter();
    hits.iter()
        .all(|hit| candidates.by_ref().any(|candidate| candidate == hit))
}
