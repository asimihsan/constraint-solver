// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Measurement access and event-local validation for one final proposal decision.

use thiserror::Error;

use crate::{
    EvaluatedScore, EvaluationStatus, LnsMemoryReport, LnsMemoryReportValidationError,
    LnsMemoryValidationContext, LnsOperatorActionValidationError, MultiLevelAcceptanceReport,
    MultiLevelAcceptanceReportValidationError, StateFingerprint,
};

use super::{LnsProposalDecisionEvent, LnsProposalDisposition};

/// Required proposal identity field.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum LnsProposalDecisionIdentityField {
    /// Caller-owned run identity.
    RunId,
    /// Caller-owned effective configuration identity.
    EffectiveConfigId,
    /// Backend candidate identity.
    CandidateId,
    /// Scoped assignment fingerprint.
    AssignmentFingerprint,
    /// Neighborhood candidate identity.
    NeighborhoodCandidateId,
    /// Pre-application state fingerprint.
    PreFingerprint,
    /// Post-application state fingerprint.
    PostFingerprint,
}

/// Proposal score role used by cross-report validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum LnsProposalDecisionScoreRole {
    /// Current/reference score.
    Current,
    /// Realized candidate score.
    Candidate,
    /// Best-so-far score.
    Best,
}

/// Proposal evidence field constrained by terminal disposition.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub enum LnsProposalDecisionEvidenceField {
    /// Pre-application fingerprint authority.
    PreFingerprint,
    /// Realized post-application fingerprint.
    PostFingerprint,
    /// Realized candidate score.
    CandidateScore,
    /// Closed trial measurement discriminant.
    Measurement,
    /// Search-memory evidence.
    Memory,
    /// Trajectory-acceptance evidence.
    Acceptance,
}

/// Event-local semantic validation failure for a proposal decision.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum LnsProposalDecisionValidationError {
    /// The complete producing operator action is malformed.
    #[error(transparent)]
    InvalidOperatorAction(#[from] LnsOperatorActionValidationError),
    /// A required stable identity is empty.
    #[error("proposal decision has empty {field:?}")]
    MissingIdentity {
        /// Closed required-identity field.
        field: LnsProposalDecisionIdentityField,
    },
    /// Event score schemas disagree without matching typed rejection evidence.
    #[error("proposal decision has mismatched {role:?} score schema")]
    ScoreSchemaMismatch {
        /// Closed score role.
        role: LnsProposalDecisionScoreRole,
    },
    /// Candidate status differs from the separately projected status.
    #[error("proposal decision candidate feasibility status disagrees with its score")]
    FeasibilityStatusMismatch,
    /// Nested memory evidence is inconsistent.
    #[error(transparent)]
    Memory(#[from] LnsMemoryReportValidationError),
    /// Nested acceptance evidence is inconsistent.
    #[error(transparent)]
    Acceptance(#[from] MultiLevelAcceptanceReportValidationError),
    /// Evidence presence or outcome disagrees with terminal disposition.
    #[error("proposal {disposition:?} has invalid {field:?}")]
    InvalidDispositionShape {
        /// Terminal disposition.
        disposition: LnsProposalDisposition,
        /// Contradictory evidence field.
        field: LnsProposalDecisionEvidenceField,
    },
    /// Redundant accepted/selected flags disagree with disposition predicates.
    #[error("proposal accepted/selected flags disagree with terminal disposition")]
    DispositionFlagsMismatch,
    /// Objective role bindings or owned deltas are malformed.
    #[error("proposal objective evidence has an invalid role or canonical shape")]
    InvalidObjectiveEvidence,
}

impl LnsProposalDecisionEvent {
    /// Authoritative candidate score, absent for stale and refused proposals.
    #[must_use]
    pub fn candidate_score(&self) -> Option<&EvaluatedScore> {
        self.evaluation
            .measured()
            .map(|measured| &measured.candidate_score)
    }

    /// Model feasibility derived solely from the measured candidate score.
    #[must_use]
    pub fn model_feasibility_status(&self) -> Option<EvaluationStatus> {
        self.candidate_score().map(|score| score.status)
    }

    /// State fingerprint from the measured candidate, when retained.
    #[must_use]
    pub fn post_fingerprint(&self) -> Option<&StateFingerprint> {
        self.evaluation.measured()?.post_fingerprint.as_ref()
    }

    /// Measured objective bindings; never fabricated for a refused trial.
    #[must_use]
    pub fn objective_bindings(&self) -> &[crate::ObjectiveObservationBinding] {
        self.evaluation
            .measured()
            .map_or(&[], |measured| &measured.objective_bindings)
    }

    /// Owned deltas from the same successful measurement.
    #[must_use]
    pub fn owned_objective_deltas(&self) -> &[crate::OwnedObjectiveDelta] {
        self.evaluation
            .measured()
            .map_or(&[], |measured| &measured.owned_objective_deltas)
    }

    /// Search-memory decision, available only after measurement.
    #[must_use]
    pub fn memory(&self) -> Option<&LnsMemoryReport> {
        self.evaluation.measured()?.memory.as_ref()
    }

    /// Acceptance decision, available only after measurement.
    #[must_use]
    pub fn acceptance(&self) -> Option<&MultiLevelAcceptanceReport> {
        self.evaluation.measured()?.acceptance.as_ref()
    }

    /// Whole original unmeasured refusal, without producer authority.
    #[must_use]
    pub const fn refusal(&self) -> Option<&crate::TrialRefusalEvidence> {
        self.evaluation.refusal()
    }

    /// Validates semantic consistency decidable from one proposal event.
    ///
    /// This is suitable for downstream consumers retaining individual events. It does not validate
    /// decision-stream schema identity, ordering, accepted-set completeness, or cross-event references.
    ///
    /// ```
    /// # fn validate_proposal(bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    /// use constraint_solver_core::LnsProposalDecisionEvent;
    ///
    /// let event: LnsProposalDecisionEvent = serde_json::from_slice(bytes)?;
    /// event.validate()?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns a typed error naming the first invalid event-local invariant.
    pub fn validate(&self) -> Result<(), LnsProposalDecisionValidationError> {
        if let Some(action) = self.operator_action.as_ref() {
            action.validate()?;
        }
        self.validate_identities()?;
        self.validate_flags()?;
        self.validate_candidate_status()?;
        self.validate_objective_evidence()?;
        self.validate_nested_reports()?;
        self.validate_disposition()
    }

    fn validate_objective_evidence(&self) -> Result<(), LnsProposalDecisionValidationError> {
        if self.objective_bindings().is_empty() {
            return if self.owned_objective_deltas().is_empty() {
                Ok(())
            } else {
                Err(LnsProposalDecisionValidationError::InvalidObjectiveEvidence)
            };
        }
        let roles = self
            .objective_bindings()
            .iter()
            .map(|binding| binding.role)
            .collect::<Vec<_>>();
        let expected = if self.disposition == LnsProposalDisposition::Stale {
            vec![
                crate::ObjectiveObservationRole::Current,
                crate::ObjectiveObservationRole::BestSoFar,
            ]
        } else {
            vec![
                crate::ObjectiveObservationRole::Current,
                crate::ObjectiveObservationRole::Candidate,
                crate::ObjectiveObservationRole::BestSoFar,
            ]
        };
        let deltas_are_canonical = self.owned_objective_deltas().iter().all(|delta| {
            !delta.matched_owners.is_empty()
                && delta
                    .matched_owners
                    .windows(2)
                    .all(|pair| matches!(pair, [left, right] if left < right))
        }) && self
            .owned_objective_deltas()
            .windows(2)
            .all(|pair| matches!(pair, [left, right] if left.component_id < right.component_id));
        if roles != expected
            || !deltas_are_canonical
            || (self.disposition == LnsProposalDisposition::Stale
                && !self.owned_objective_deltas().is_empty())
        {
            return Err(LnsProposalDecisionValidationError::InvalidObjectiveEvidence);
        }
        Ok(())
    }

    fn validate_identities(&self) -> Result<(), LnsProposalDecisionValidationError> {
        for (empty, field) in [
            (
                self.identity.step.run_id.is_empty(),
                LnsProposalDecisionIdentityField::RunId,
            ),
            (
                self.effective_config_id.is_empty(),
                LnsProposalDecisionIdentityField::EffectiveConfigId,
            ),
            (
                self.identity.candidate_id.as_str().is_empty(),
                LnsProposalDecisionIdentityField::CandidateId,
            ),
            (
                self.identity.assignment_fingerprint.as_str().is_empty(),
                LnsProposalDecisionIdentityField::AssignmentFingerprint,
            ),
            (
                self.identity.neighborhood_candidate_id.is_empty(),
                LnsProposalDecisionIdentityField::NeighborhoodCandidateId,
            ),
        ] {
            if empty {
                return Err(LnsProposalDecisionValidationError::MissingIdentity { field });
            }
        }
        validate_optional_fingerprint(
            self.pre_fingerprint.as_ref(),
            LnsProposalDecisionIdentityField::PreFingerprint,
        )?;
        validate_optional_fingerprint(
            self.post_fingerprint(),
            LnsProposalDecisionIdentityField::PostFingerprint,
        )
    }

    const fn validate_flags(&self) -> Result<(), LnsProposalDecisionValidationError> {
        if self.accepted_set_member != self.disposition.accepted_set_member()
            || self.selected != self.disposition.selected()
        {
            Err(LnsProposalDecisionValidationError::DispositionFlagsMismatch)
        } else {
            Ok(())
        }
    }

    fn validate_candidate_status(&self) -> Result<(), LnsProposalDecisionValidationError> {
        if self.candidate_score().map(|score| score.status) == self.model_feasibility_status() {
            Ok(())
        } else {
            Err(LnsProposalDecisionValidationError::FeasibilityStatusMismatch)
        }
    }

    fn validate_nested_reports(&self) -> Result<(), LnsProposalDecisionValidationError> {
        if let Some(acceptance) = self.acceptance() {
            acceptance.validate()?;
            for (actual, expected, role) in [
                (
                    &acceptance.current,
                    &self.current_score,
                    LnsProposalDecisionScoreRole::Current,
                ),
                (
                    &acceptance.best,
                    &self.best_so_far_before_decision,
                    LnsProposalDecisionScoreRole::Best,
                ),
            ] {
                if actual != expected {
                    return Err(LnsProposalDecisionValidationError::ScoreSchemaMismatch { role });
                }
            }
            if self.candidate_score() != Some(&acceptance.candidate) {
                return Err(LnsProposalDecisionValidationError::ScoreSchemaMismatch {
                    role: LnsProposalDecisionScoreRole::Candidate,
                });
            }
        } else {
            self.validate_unreported_score_schemas()?;
        }
        if let (Some(memory), Some(candidate)) = (self.memory(), self.candidate_score()) {
            memory.validate_against(
                LnsMemoryValidationContext::builder()
                    .pre_fingerprint(self.pre_fingerprint.as_ref())
                    .post_fingerprint(self.post_fingerprint())
                    .current_score(&self.current_score)
                    .candidate_score(candidate)
                    .best_score(&self.best_so_far_before_decision)
                    .build(),
            )?;
        }
        Ok(())
    }

    fn validate_unreported_score_schemas(&self) -> Result<(), LnsProposalDecisionValidationError> {
        let current = self.current_score.score.schema();
        if self.best_so_far_before_decision.score.schema() != current {
            return Err(LnsProposalDecisionValidationError::ScoreSchemaMismatch {
                role: LnsProposalDecisionScoreRole::Best,
            });
        }
        if self
            .candidate_score()
            .is_some_and(|score| score.score.schema() != current)
        {
            return Err(LnsProposalDecisionValidationError::ScoreSchemaMismatch {
                role: LnsProposalDecisionScoreRole::Candidate,
            });
        }
        Ok(())
    }

    fn validate_disposition(&self) -> Result<(), LnsProposalDecisionValidationError> {
        let measurement_matches = matches!(
            (&self.evaluation, self.disposition),
            (
                crate::TrialMeasurement::NotEvaluated,
                LnsProposalDisposition::Stale
            ) | (
                crate::TrialMeasurement::Refused(_),
                LnsProposalDisposition::EvaluationRefused
            ) | (
                crate::TrialMeasurement::Evaluated(_),
                LnsProposalDisposition::MemoryVetoed
                    | LnsProposalDisposition::AcceptanceRejected
                    | LnsProposalDisposition::AcceptedUnselected
                    | LnsProposalDisposition::SelectedApplied
            )
        );
        self.require_presence(
            measurement_matches,
            LnsProposalDecisionEvidenceField::Measurement,
        )?;
        match self.disposition {
            LnsProposalDisposition::Stale => self.validate_stale(),
            LnsProposalDisposition::EvaluationRefused => Ok(()),
            LnsProposalDisposition::MemoryVetoed => self.validate_memory_veto(),
            LnsProposalDisposition::AcceptanceRejected => self.validate_acceptance(false),
            LnsProposalDisposition::AcceptedUnselected
            | LnsProposalDisposition::SelectedApplied => self.validate_acceptance(true),
        }
    }

    fn validate_stale(&self) -> Result<(), LnsProposalDecisionValidationError> {
        self.require_presence(
            self.pre_fingerprint.is_some(),
            LnsProposalDecisionEvidenceField::PreFingerprint,
        )?;
        self.require_presence(
            self.post_fingerprint().is_none(),
            LnsProposalDecisionEvidenceField::PostFingerprint,
        )?;
        self.require_presence(
            self.candidate_score().is_none(),
            LnsProposalDecisionEvidenceField::CandidateScore,
        )?;
        self.require_presence(
            self.memory().is_none(),
            LnsProposalDecisionEvidenceField::Memory,
        )?;
        self.require_presence(
            self.acceptance().is_none(),
            LnsProposalDecisionEvidenceField::Acceptance,
        )
    }

    fn validate_memory_veto(&self) -> Result<(), LnsProposalDecisionValidationError> {
        self.require_presence(
            self.candidate_score().is_some(),
            LnsProposalDecisionEvidenceField::CandidateScore,
        )?;
        self.require_presence(
            crate::lns::memory::memory_rejects(self.memory()),
            LnsProposalDecisionEvidenceField::Memory,
        )?;
        self.require_presence(
            self.acceptance().is_none(),
            LnsProposalDecisionEvidenceField::Acceptance,
        )
    }

    fn validate_acceptance(
        &self,
        accepted: bool,
    ) -> Result<(), LnsProposalDecisionValidationError> {
        self.require_presence(
            self.candidate_score().is_some(),
            LnsProposalDecisionEvidenceField::CandidateScore,
        )?;
        self.require_presence(
            !crate::lns::memory::memory_rejects(self.memory()),
            LnsProposalDecisionEvidenceField::Memory,
        )?;
        self.require_presence(
            self.acceptance()
                .is_some_and(|report| report.accepted() == accepted),
            LnsProposalDecisionEvidenceField::Acceptance,
        )
    }

    const fn require_presence(
        &self,
        valid: bool,
        field: LnsProposalDecisionEvidenceField,
    ) -> Result<(), LnsProposalDecisionValidationError> {
        if valid {
            Ok(())
        } else {
            Err(
                LnsProposalDecisionValidationError::InvalidDispositionShape {
                    disposition: self.disposition,
                    field,
                },
            )
        }
    }
}

fn validate_optional_fingerprint(
    fingerprint: Option<&crate::StateFingerprint>,
    field: LnsProposalDecisionIdentityField,
) -> Result<(), LnsProposalDecisionValidationError> {
    if fingerprint.is_some_and(|value| value.as_str().is_empty()) {
        Err(LnsProposalDecisionValidationError::MissingIdentity { field })
    } else {
        Ok(())
    }
}
