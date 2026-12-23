// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Evidence-only transcripts for exact operator-selector invocations.

use crate::sha256::hex_digest;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

use crate::{
    DomainEvidenceRef, LnsOperatorAction, Neighborhood, OperatorSelectionRecord,
    OperatorSelectionVisitOccurrence, OperatorVisitFailureCode, OperatorVisitIneligibleReason,
    OperatorVisitNoProposalReason, OperatorVisitUnsupportedCode, OperatorVisitWorkExhaustedCode,
};

/// Rich result returned by an invoked child neighborhood selector.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NeighborhoodSelectionAttempt {
    /// Closed result of the invocation.
    pub outcome: NeighborhoodSelectionAttemptOutcome,
    /// Payload-free references supplied by the caller-owned domain schema.
    pub domain_evidence: Vec<DomainEvidenceRef>,
}

impl NeighborhoodSelectionAttempt {
    /// Creates a selected-neighborhood result without domain references.
    #[must_use]
    pub fn selected(neighborhood: Neighborhood) -> Self {
        Self {
            outcome: NeighborhoodSelectionAttemptOutcome::Selected(Box::new(neighborhood)),
            domain_evidence: Vec::new(),
        }
    }

    /// Creates an ineligible result matching the legacy `None` contract.
    #[must_use]
    pub const fn ineligible(reason: OperatorVisitIneligibleReason) -> Self {
        Self {
            outcome: NeighborhoodSelectionAttemptOutcome::Ineligible { reason },
            domain_evidence: Vec::new(),
        }
    }

    /// Attaches caller-owned evidence references to this result.
    #[must_use]
    pub fn with_domain_evidence(mut self, domain_evidence: Vec<DomainEvidenceRef>) -> Self {
        self.domain_evidence = domain_evidence;
        self
    }
}

/// Closed evidence draft for one child-selector invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NeighborhoodSelectionAttemptOutcome {
    /// The child selected a usable neighborhood.
    Selected(Box<Neighborhood>),
    /// The child was not eligible at the supplied state.
    Ineligible {
        /// Stable generic ineligibility reason.
        reason: OperatorVisitIneligibleReason,
    },
    /// The child was eligible but produced no proposal scope.
    EligibleNoProposal {
        /// Stable generic no-proposal reason.
        reason: OperatorVisitNoProposalReason,
    },
    /// The child determined that its output would not change the input.
    UnchangedNoOp,
    /// A required generic capability was unavailable.
    Unsupported {
        /// Stable unsupported-capability code.
        code: OperatorVisitUnsupportedCode,
    },
    /// A deterministic work allowance was exhausted.
    DeterministicWorkExhausted {
        /// Stable exhausted-work code.
        code: OperatorVisitWorkExhaustedCode,
    },
    /// The invocation failed under a closed generic category.
    Failed {
        /// Stable generic failure code.
        code: OperatorVisitFailureCode,
    },
}

/// One exact invoked portfolio slot, before repair realizes proposals.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorSelectionAttemptRecord {
    /// Canonical action configured for the invoked slot.
    pub action: LnsOperatorAction,
    /// Exact selection/sweep occurrence and stable registration index.
    pub occurrence: OperatorSelectionVisitOccurrence,
    /// Exact slot record captured when this invocation completed.
    pub selection_record: OperatorSelectionRecord,
    /// Closed result draft; selected neighborhoods remain in the result value.
    pub outcome: OperatorSelectionAttemptOutcomeDraft,
    /// Payload-coupled receipt for the selected neighborhood, absent otherwise.
    pub selected_receipt: Option<SelectedNeighborhoodReceipt>,
    /// Payload-free references supplied by the child selector.
    pub domain_evidence: Vec<DomainEvidenceRef>,
}

/// Exact occurrence and payload digest coupling a selected attempt to its neighborhood.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SelectedNeighborhoodReceipt {
    occurrence: OperatorSelectionVisitOccurrence,
    payload_sha256: String,
}

impl SelectedNeighborhoodReceipt {
    /// Creates a receipt over the exact enriched neighborhood returned to the solver.
    #[must_use]
    pub fn new(occurrence: OperatorSelectionVisitOccurrence, neighborhood: &Neighborhood) -> Self {
        let bytes = serde_json::to_vec(neighborhood).unwrap_or_default();
        Self {
            occurrence,
            payload_sha256: hex_digest(bytes),
        }
    }

    fn matches(
        &self,
        occurrence: &OperatorSelectionVisitOccurrence,
        neighborhood: &Neighborhood,
    ) -> bool {
        self == &Self::new(occurrence.clone(), neighborhood)
    }
}

/// Serializable closed attempt outcome that does not duplicate a neighborhood.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OperatorSelectionAttemptOutcomeDraft {
    /// A neighborhood was selected for bounded repair.
    Selected,
    /// The child was ineligible.
    Ineligible {
        /// Stable generic ineligibility reason.
        reason: OperatorVisitIneligibleReason,
    },
    /// The child was eligible but produced no scope.
    EligibleNoProposal {
        /// Stable generic no-proposal reason.
        reason: OperatorVisitNoProposalReason,
    },
    /// The child reported an unchanged/no-op result.
    UnchangedNoOp,
    /// A generic capability was unsupported.
    Unsupported {
        /// Stable unsupported-capability code.
        code: OperatorVisitUnsupportedCode,
    },
    /// Deterministic work was exhausted.
    DeterministicWorkExhausted {
        /// Stable exhausted-work code.
        code: OperatorVisitWorkExhaustedCode,
    },
    /// The invocation failed.
    Failed {
        /// Stable generic failure code.
        code: OperatorVisitFailureCode,
    },
}

impl From<&NeighborhoodSelectionAttemptOutcome> for OperatorSelectionAttemptOutcomeDraft {
    fn from(value: &NeighborhoodSelectionAttemptOutcome) -> Self {
        match value {
            NeighborhoodSelectionAttemptOutcome::Selected(_) => Self::Selected,
            NeighborhoodSelectionAttemptOutcome::Ineligible { reason } => {
                Self::Ineligible { reason: *reason }
            }
            NeighborhoodSelectionAttemptOutcome::EligibleNoProposal { reason } => {
                Self::EligibleNoProposal { reason: *reason }
            }
            NeighborhoodSelectionAttemptOutcome::UnchangedNoOp => Self::UnchangedNoOp,
            NeighborhoodSelectionAttemptOutcome::Unsupported { code } => {
                Self::Unsupported { code: *code }
            }
            NeighborhoodSelectionAttemptOutcome::DeterministicWorkExhausted { code } => {
                Self::DeterministicWorkExhausted { code: *code }
            }
            NeighborhoodSelectionAttemptOutcome::Failed { code } => Self::Failed { code: *code },
        }
    }
}

/// Ordered exact invocation transcript for one selection or sweep request.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorSelectionTranscript {
    /// Solver-owned occurrence shared by every invoked attempt in this request.
    pub selection_ordinal: u64,
    /// Invoked slots in actual child-call order.
    pub attempts: Vec<OperatorSelectionAttemptRecord>,
}

/// Selected invocation receipt retained until repair realization is known.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingNeighborhoodOperatorVisit {
    /// Exact synthetic or ordinary selection step that invoked the operator.
    pub step: crate::LnsStepDecisionIdentity,
    /// Earlier terminal attempts deferred with an ordinary selected step.
    pub preceding_attempts: Vec<OperatorSelectionAttemptRecord>,
    /// Exact selection/sweep occurrence.
    pub occurrence: OperatorSelectionVisitOccurrence,
    /// Full selector record at invocation.
    pub selection_record: OperatorSelectionRecord,
    /// Canonical configured action.
    pub action: LnsOperatorAction,
    /// Exact searchable state at invocation.
    pub source_visit: crate::SearchStateVisitIdentity,
    /// Payload-free caller-owned evidence references.
    pub domain_evidence: Vec<DomainEvidenceRef>,
}

/// Ordinary selection result plus its exact invocation transcript.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorSelectionAttemptResult {
    /// Selected neighborhood, if any child selected one.
    pub neighborhood: Option<Neighborhood>,
    /// Every invoked portfolio slot in call order.
    pub transcript: OperatorSelectionTranscript,
    /// Typed policy failure that terminated this selection.
    pub policy_error: Option<super::error::OperatorSelectionPolicyError>,
}

/// Exploration sweep result plus its exact invocation transcript.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperatorSelectionSweepResult {
    /// Selected neighborhoods in legacy sweep order.
    pub neighborhoods: Vec<Neighborhood>,
    /// Every invoked portfolio slot across all rounds in call order.
    pub transcript: OperatorSelectionTranscript,
}

impl OperatorSelectionAttemptResult {
    /// Validates the exact ordinary invocation shape and selected payload receipt.
    pub fn validate(&self) -> Result<(), OperatorSelectionTranscriptError> {
        validate_operator_selection_transcript(
            &self.transcript,
            self.neighborhood.as_slice(),
            self.transcript.selection_ordinal,
            OperatorSelectionTranscriptRequest::Ordinary,
        )
    }
}

impl OperatorSelectionSweepResult {
    /// Validates an exact sweep invocation and every selected payload receipt.
    pub fn validate(&self, rounds: u64) -> Result<(), OperatorSelectionTranscriptError> {
        validate_operator_selection_transcript(
            &self.transcript,
            &self.neighborhoods,
            self.transcript.selection_ordinal,
            OperatorSelectionTranscriptRequest::Sweep { rounds },
        )
    }
}

/// Evidence-only selector transcript could not allocate an exact occurrence.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum OperatorSelectionTranscriptError {
    /// The selector does not publish the exact evidence-only invocation path.
    #[error("selector does not provide an exact operator selection transcript")]
    ExactTranscriptUnavailable,
    /// The evidence-only selection occurrence counter was exhausted.
    #[error("operator selection transcript occurrence overflow")]
    OccurrenceOverflow,
    /// Evidence recorder rejected a selector transcript before domain mutation.
    #[error("operator selection transcript contains invalid decision evidence")]
    InvalidDecisionEvidence,
    /// The selection policy failed with a typed error.
    #[error("operator selection policy failed: {error}")]
    PolicyFailed {
        /// Typed policy failure.
        error: super::error::OperatorSelectionPolicyError,
    },
}

/// Expected invocation shape at the evidence front door.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OperatorSelectionTranscriptRequest {
    Ordinary,
    Sweep { rounds: u64 },
}

fn validate_operator_selection_transcript(
    transcript: &OperatorSelectionTranscript,
    neighborhoods: &[Neighborhood],
    expected_ordinal: u64,
    request: OperatorSelectionTranscriptRequest,
) -> Result<(), OperatorSelectionTranscriptError> {
    if transcript.selection_ordinal != expected_ordinal {
        return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
    }
    let mut selected_index = 0_usize;
    let mut previous_key: Option<(Option<u64>, u64)> = None;
    for (position, attempt) in transcript.attempts.iter().enumerate() {
        let occurrence = &attempt.occurrence;
        let shape_valid = occurrence.selection_ordinal == expected_ordinal
            && match request {
                OperatorSelectionTranscriptRequest::Ordinary => {
                    occurrence.kind == crate::OperatorSelectionVisitKind::Selected
                        && occurrence.sweep_round.is_none()
                        && !transcript.attempts[..position]
                            .iter()
                            .any(|prior| prior.occurrence.record_index == occurrence.record_index)
                }
                OperatorSelectionTranscriptRequest::Sweep { rounds } => {
                    occurrence.kind == crate::OperatorSelectionVisitKind::Sweep
                        && occurrence.sweep_round.is_some_and(|round| round < rounds)
                        && previous_key.is_none_or(|(prior_round, prior_index)| {
                            match (prior_round, occurrence.sweep_round) {
                                (Some(prior), Some(current)) if current == prior => {
                                    occurrence.record_index == prior_index.saturating_add(1)
                                }
                                (Some(prior), Some(current)) => {
                                    current == prior.saturating_add(1)
                                        && occurrence.record_index == 0
                                }
                                _ => false,
                            }
                        })
                        && (previous_key.is_some() || occurrence.record_index == 0)
                }
            };
        let selected = matches!(
            attempt.outcome,
            OperatorSelectionAttemptOutcomeDraft::Selected
        );
        if !shape_valid
            || attempt.selection_record.operator_id != attempt.action.operator_id
            || attempt.selection_record.selected != selected
            || attempt.selected_receipt.is_some() != selected
        {
            return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
        }
        if selected {
            let Some(neighborhood) = neighborhoods.get(selected_index) else {
                return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
            };
            if !attempt
                .selected_receipt
                .as_ref()
                .is_some_and(|receipt| receipt.matches(occurrence, neighborhood))
            {
                return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
            }
            selected_index += 1;
        }
        previous_key = Some((occurrence.sweep_round, occurrence.record_index));
    }
    if selected_index != neighborhoods.len()
        || matches!(request, OperatorSelectionTranscriptRequest::Ordinary)
            && (selected_index > 1
                || transcript
                    .attempts
                    .iter()
                    .enumerate()
                    .any(|(index, attempt)| {
                        matches!(
                            attempt.outcome,
                            OperatorSelectionAttemptOutcomeDraft::Selected
                        ) && index + 1 != transcript.attempts.len()
                    }))
    {
        return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
    }
    if let OperatorSelectionTranscriptRequest::Sweep { rounds } = request
        && !transcript.attempts.is_empty()
    {
        validate_complete_sweep(transcript, rounds)?;
    }
    Ok(())
}

fn validate_complete_sweep(
    transcript: &OperatorSelectionTranscript,
    rounds: u64,
) -> Result<(), OperatorSelectionTranscriptError> {
    let mut by_round = BTreeMap::<u64, Vec<(u64, &LnsOperatorAction)>>::new();
    for attempt in &transcript.attempts {
        let Some(round) = attempt.occurrence.sweep_round else {
            return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
        };
        by_round
            .entry(round)
            .or_default()
            .push((attempt.occurrence.record_index, &attempt.action));
    }
    let Some(first) = by_round.get(&0) else {
        return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
    };
    if u64::try_from(by_round.len()).ok() != Some(rounds) {
        return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
    }
    for round in 0..rounds {
        let Some(observed) = by_round.get(&round) else {
            return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
        };
        if observed.len() != first.len()
            || observed
                .iter()
                .zip(first)
                .any(|(actual, expected)| actual.0 != expected.0 || actual.1 != expected.1)
        {
            return Err(OperatorSelectionTranscriptError::InvalidDecisionEvidence);
        }
    }
    Ok(())
}
