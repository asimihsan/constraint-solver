// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Structural helpers for lifecycle validation.
//!
//! The search-state cursor helpers that used to live here are gone. They
//! existed to borrow "one of two validator-owned states" -- a live visit
//! and a separate optional trajectory -- and each one restated a rule that
//! `SearchSource` already owns. The validator now holds a `SearchSource` and
//! asks it, so the lint exemptions those borrows needed are gone with them.

use super::super::{LnsDecisionStreamError, SearchStateVisitIdentity, TerminalReturnedStateSource};

/// Mutable accounting and typed ownership evidence for one realized visit.
pub(super) struct RealizedOperatorVisit {
    expected: u64,
    observed: u64,
    domain_evidence: Vec<crate::DomainEvidenceRef>,
    parent: crate::OperatorVisitParent,
}

impl RealizedOperatorVisit {
    pub(super) fn new(
        expected: u64,
        domain_evidence: Vec<crate::DomainEvidenceRef>,
        parent: crate::OperatorVisitParent,
    ) -> Self {
        Self {
            expected,
            observed: 0,
            domain_evidence,
            parent,
        }
    }

    pub(super) const fn expected_count(&self) -> u64 {
        self.expected
    }

    pub(super) const fn observed_count(&self) -> u64 {
        self.observed
    }

    pub(super) fn set_observed_count(&mut self, observed: u64) {
        self.observed = observed;
    }

    pub(super) fn increment_observed_count(&mut self) -> Option<()> {
        self.observed = self.observed.checked_add(1)?;
        Some(())
    }

    pub(super) const fn parent(&self) -> &crate::OperatorVisitParent {
        &self.parent
    }

    pub(super) fn action(&self) -> Option<&crate::LnsOperatorAction> {
        match &self.parent {
            crate::OperatorVisitParent::Neighborhood { action, .. } => Some(action.as_ref()),
            crate::OperatorVisitParent::PreLns { .. }
            | crate::OperatorVisitParent::ProposalRefinement { .. } => None,
        }
    }

    pub(super) fn domain_evidence(&self) -> &[crate::DomainEvidenceRef] {
        &self.domain_evidence
    }
}

pub(super) type RealizedOperatorVisits =
    std::collections::BTreeMap<crate::OperatorVisitId, RealizedOperatorVisit>;

pub(super) fn validate_dense_record_ordinals(
    events: &[super::super::LnsDecisionEvent],
) -> Result<(), LnsDecisionStreamError> {
    for (index, event) in events.iter().enumerate() {
        let expected = u64::try_from(index)
            .map_err(|_error| LnsDecisionStreamError::IdentityIntegerOverflow)?;
        if super::super::event_access::record_ordinal(event)
            != super::super::DecisionRecordOrdinal(expected)
        {
            return Err(LnsDecisionStreamError::InvalidDecisionRecordOrdinal);
        }
    }
    Ok(())
}

pub(super) fn valid_terminal_source(
    terminal: &super::super::TerminalReturnedStateTransition,
    start: &super::super::SearchRunStartedTransition,
    live_score: &crate::EvaluatedScore,
    live_fingerprint: Option<&crate::StateFingerprint>,
    live_selection: super::state::LiveSelection,
) -> bool {
    use super::state::LiveSelection;
    use crate::LnsLifecycleRestoreOutcome::Restored;
    match terminal.source {
        TerminalReturnedStateSource::BestKnown => {
            terminal.requested_restore_outcome == Some(Restored)
                && terminal.compensation_outcome.is_none()
        }
        TerminalReturnedStateSource::RunStart => {
            live_selection == LiveSelection::RunStart
                && terminal.returned_score == start.initial_score
                && terminal.returned_fingerprint == start.initial_fingerprint
                && valid_latest_source_outcomes(
                    terminal.requested_restore_outcome,
                    terminal.compensation_outcome,
                )
        }
        TerminalReturnedStateSource::PreLnsSeed => {
            live_selection == LiveSelection::PreLnsSeed
                && &terminal.returned_score == live_score
                && terminal.returned_fingerprint.as_ref() == live_fingerprint
                && valid_latest_source_outcomes(
                    terminal.requested_restore_outcome,
                    terminal.compensation_outcome,
                )
        }
        TerminalReturnedStateSource::LastAccepted => {
            live_selection == LiveSelection::CommittedProposal
                && valid_latest_source_outcomes(
                    terminal.requested_restore_outcome,
                    terminal.compensation_outcome,
                )
        }
        TerminalReturnedStateSource::FailedRestoreResidue => {
            super::super::lifecycle_model::terminal_restore_left_residue(
                terminal.requested_restore_outcome,
                terminal.compensation_outcome,
            )
        }
    }
}

const fn valid_latest_source_outcomes(
    requested: Option<crate::LnsLifecycleRestoreOutcome>,
    compensation: Option<crate::LnsLifecycleRestoreOutcome>,
) -> bool {
    use crate::LnsLifecycleRestoreOutcome::{
        CompensatedLatestAccepted, FingerprintMismatch, NotAttempted, Rejected, ScoreMismatch,
        Unsupported,
    };
    matches!((requested, compensation), (None, None))
        || matches!(
            (requested, compensation),
            (
                Some(Unsupported | Rejected),
                Some(NotAttempted | CompensatedLatestAccepted | Unsupported | Rejected)
            ) | (
                Some(ScoreMismatch | FingerprintMismatch),
                Some(CompensatedLatestAccepted)
            )
        )
}

pub(super) fn mint(
    last_minted: &mut SearchStateVisitIdentity,
    result: &SearchStateVisitIdentity,
) -> Result<(), LnsDecisionStreamError> {
    if last_minted.run_id != result.run_id
        || last_minted.ordinal.checked_next() != Some(result.ordinal)
    {
        return Err(LnsDecisionStreamError::InvalidVisitContinuity {
            reason: crate::VisitContinuityViolation::VisitOrdinalNotConsecutive {
                last_minted: last_minted.clone(),
                result: result.clone(),
            },
        });
    }
    *last_minted = result.clone();
    Ok(())
}
