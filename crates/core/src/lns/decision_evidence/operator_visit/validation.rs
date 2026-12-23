// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validation for exact operator-visit evidence.

use std::collections::BTreeMap;

use thiserror::Error;

use super::{
    OPERATOR_VISIT_EVENT_SCHEMA_VERSION, OperatorSelectionVisitKind, OperatorVisitEvent,
    OperatorVisitOutcome, OperatorVisitParent, OperatorVisitParentId,
};
use crate::{
    DomainEvidenceRef, DomainEvidenceRefValidationError, LnsEvidencePolicyConfig,
    LnsOperatorActionValidationError,
};

/// Stateful validator for parent-local checked visit ordinals.
#[derive(Debug, Default)]
pub struct OperatorVisitSequence {
    next_by_parent: BTreeMap<OperatorVisitParentId, u64>,
}

impl OperatorVisitSequence {
    /// Validates and consumes the next event in canonical append order.
    pub fn observe(
        &mut self,
        event: &OperatorVisitEvent,
        policy: &LnsEvidencePolicyConfig,
    ) -> Result<(), OperatorVisitValidationError> {
        validate_event_intrinsic(event)?;
        validate_domain_evidence_refs(&event.domain_evidence, policy)?;
        self.consume_ordinal(event)
    }

    fn consume_ordinal(
        &mut self,
        event: &OperatorVisitEvent,
    ) -> Result<(), OperatorVisitValidationError> {
        let expected = self
            .next_by_parent
            .entry(event.id.parent.clone())
            .or_default();
        if event.id.parent_visit_ordinal != *expected {
            return Err(OperatorVisitValidationError::NonCanonicalParentOrdinal {
                expected: *expected,
                actual: event.id.parent_visit_ordinal,
            });
        }
        *expected = expected
            .checked_add(1)
            .ok_or(OperatorVisitValidationError::VisitOrdinalOverflow)?;
        Ok(())
    }
}

/// Invalid operator-visit evidence.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum OperatorVisitValidationError {
    /// Event schema is unsupported.
    #[error("unsupported operator visit schema version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the caller.
        actual: u32,
    },
    /// Role disagrees with the closed parent variant.
    #[error("operator visit role does not match its typed parent")]
    RoleParentMismatch,
    /// Compact and full parent identities disagree.
    #[error("operator visit ID does not match its full typed parent")]
    ParentIdentityMismatch,
    /// A nested identity belongs to another run.
    #[error("operator visit contains a cross-run identity")]
    CrossRunIdentity,
    /// Run or runtime operator identity was empty.
    #[error("operator run and runtime identities must not be empty")]
    EmptyIdentity,
    /// The complete neighborhood action identity is malformed.
    #[error(transparent)]
    InvalidAction(#[from] LnsOperatorActionValidationError),
    /// Sweep kind and sweep ordinal disagree.
    #[error("selection kind and sweep-round presence disagree")]
    InvalidSelectionOccurrence,
    /// Selector record and canonical action disagree.
    #[error("selected action and selection record identify different operators")]
    SelectionActionMismatch,
    /// Candidate realization reported zero candidates.
    #[error("candidates-realized outcome must report a nonzero proposal count")]
    ZeroRealizedCandidates,
    /// Visit ordinal was not the next ordinal for its parent.
    #[error("expected parent-local visit ordinal {expected}, got {actual}")]
    NonCanonicalParentOrdinal {
        /// Next required parent-local ordinal.
        expected: u64,
        /// Supplied parent-local ordinal.
        actual: u64,
    },
    /// Parent-local visit ordinal could not advance.
    #[error("operator parent-local visit ordinal overflowed")]
    VisitOrdinalOverflow,
    /// Aggregate evidence declarations overflowed.
    #[error("domain evidence declaration total overflowed")]
    DomainEvidenceTotalOverflow,
    /// Aggregate evidence bytes exceeded policy.
    #[error("domain evidence payload bytes {actual} exceed per-visit maximum {maximum}")]
    DomainEvidenceBytesExceeded {
        /// Aggregate declared bytes.
        actual: u64,
        /// Inclusive configured maximum.
        maximum: u64,
    },
    /// Aggregate evidence subjects exceeded policy.
    #[error("domain evidence subject count {actual} exceeds per-visit maximum {maximum}")]
    DomainEvidenceSubjectsExceeded {
        /// Aggregate declared subjects.
        actual: u64,
        /// Inclusive configured maximum.
        maximum: u64,
    },
    /// One caller-owned evidence reference was invalid.
    #[error(transparent)]
    DomainEvidence(#[from] DomainEvidenceRefValidationError),
    /// Role-specific deterministic work evidence was missing, unexpected, or inconsistent.
    #[error("operator work evidence is missing or inconsistent for its role")]
    RefinementWorkMismatch,
}

fn validate_event_intrinsic(
    event: &OperatorVisitEvent,
) -> Result<(), OperatorVisitValidationError> {
    if event.schema_version != OPERATOR_VISIT_EVENT_SCHEMA_VERSION {
        return Err(OperatorVisitValidationError::UnsupportedVersion {
            expected: OPERATOR_VISIT_EVENT_SCHEMA_VERSION,
            actual: event.schema_version,
        });
    }
    if event.id.run_id.trim().is_empty() {
        return Err(OperatorVisitValidationError::EmptyIdentity);
    }
    if event.role != event.parent.role() {
        return Err(OperatorVisitValidationError::RoleParentMismatch);
    }
    if event.id.parent != event.parent.parent_id() {
        return Err(OperatorVisitValidationError::ParentIdentityMismatch);
    }
    if event.id.run_id != event.parent.source_visit().run_id {
        return Err(OperatorVisitValidationError::CrossRunIdentity);
    }
    validate_parent(&event.id.run_id, &event.parent)?;
    match (&event.parent, &event.pre_lns_work, &event.refinement_work) {
        (OperatorVisitParent::PreLns { operator_id, .. }, Some(work), None)
            if pre_lns_work_matches(&event.id.run_id, operator_id, work) => {}
        (
            OperatorVisitParent::ProposalRefinement {
                candidate,
                schedule_slot,
                operator_id,
                ..
            },
            None,
            Some(work),
        ) if refinement_work_matches(&event.id.run_id, operator_id, candidate, work) => {}
        (
            OperatorVisitParent::PreLns { .. } | OperatorVisitParent::ProposalRefinement { .. },
            _,
            _,
        )
        | (OperatorVisitParent::Neighborhood { .. }, Some(_), _)
        | (OperatorVisitParent::Neighborhood { .. }, _, Some(_)) => {
            return Err(OperatorVisitValidationError::RefinementWorkMismatch);
        }
        (OperatorVisitParent::Neighborhood { .. }, None, None) => {}
    }
    if matches!(
        event.outcome,
        OperatorVisitOutcome::CandidatesRealized { proposal_count: 0 }
    ) {
        return Err(OperatorVisitValidationError::ZeroRealizedCandidates);
    }
    for reference in &event.domain_evidence {
        reference.validate_intrinsic()?;
    }
    Ok(())
}

fn pre_lns_work_matches(
    _run_id: &str,
    _operator_id: &str,
    work: &crate::OperatorWorkEvidence,
) -> bool {
    work.is_consistent()
        && work.rng.stream_id.as_str().starts_with("pre-lns:")
        && work.rng.stream_id.as_str() == work.draft_attempts.reset_identity
}

fn refinement_work_matches(
    run_id: &str,
    operator_id: &str,
    candidate: &crate::PreRefinementCandidateOccurrence,
    work: &crate::OperatorWorkEvidence,
) -> bool {
    let typed_operator_id = crate::LnsOperatorId::from(operator_id);
    let (expected_stream, expected_reset) =
        crate::lns::operator_lifecycle::refinement_work_identity(
            run_id,
            &typed_operator_id,
            candidate,
        );
    work.is_consistent()
        && work.rng.stream_id == expected_stream
        && work.draft_attempts.reset_identity == expected_reset
}

fn validate_parent(
    run_id: &str,
    parent: &OperatorVisitParent,
) -> Result<(), OperatorVisitValidationError> {
    match parent {
        OperatorVisitParent::PreLns { operator_id, .. } if operator_id.trim().is_empty() => {
            Err(OperatorVisitValidationError::EmptyIdentity)
        }
        OperatorVisitParent::ProposalRefinement {
            candidate,
            operator_id,
            ..
        } if operator_id.trim().is_empty()
            || candidate.source_candidate_id.as_str().trim().is_empty()
            || candidate
                .source_assignment_fingerprint
                .as_str()
                .trim()
                .is_empty() =>
        {
            Err(OperatorVisitValidationError::EmptyIdentity)
        }
        OperatorVisitParent::Neighborhood {
            step,
            occurrence,
            selection_record,
            action,
            ..
        } => {
            if step.run_id != run_id {
                return Err(OperatorVisitValidationError::CrossRunIdentity);
            }
            let sweep_matches = matches!(occurrence.kind, OperatorSelectionVisitKind::Sweep)
                == occurrence.sweep_round.is_some();
            if !sweep_matches {
                return Err(OperatorVisitValidationError::InvalidSelectionOccurrence);
            }
            action.validate()?;
            if selection_record.operator_id.as_str().trim().is_empty() {
                return Err(OperatorVisitValidationError::EmptyIdentity);
            }
            if selection_record.operator_id != action.operator_id {
                return Err(OperatorVisitValidationError::SelectionActionMismatch);
            }
            Ok(())
        }
        OperatorVisitParent::PreLns { .. } | OperatorVisitParent::ProposalRefinement { .. } => {
            Ok(())
        }
    }
}

pub(in crate::lns) fn validate_domain_evidence_refs(
    references: &[DomainEvidenceRef],
    policy: &LnsEvidencePolicyConfig,
) -> Result<(), OperatorVisitValidationError> {
    let mut bytes = 0_u64;
    let mut subjects = 0_u64;
    for reference in references {
        reference.validate(policy)?;
        bytes = bytes
            .checked_add(reference.payload_bytes)
            .ok_or(OperatorVisitValidationError::DomainEvidenceTotalOverflow)?;
        subjects = subjects
            .checked_add(reference.subject_count)
            .ok_or(OperatorVisitValidationError::DomainEvidenceTotalOverflow)?;
    }
    if bytes > policy.max_referenced_payload_bytes_per_visit {
        return Err(OperatorVisitValidationError::DomainEvidenceBytesExceeded {
            actual: bytes,
            maximum: policy.max_referenced_payload_bytes_per_visit,
        });
    }
    if subjects > policy.max_referenced_subjects_per_visit {
        return Err(
            OperatorVisitValidationError::DomainEvidenceSubjectsExceeded {
                actual: subjects,
                maximum: policy.max_referenced_subjects_per_visit,
            },
        );
    }
    Ok(())
}
