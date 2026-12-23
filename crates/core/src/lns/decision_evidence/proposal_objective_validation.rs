// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Cross-validates proposal objective bindings against their immutable run contract.

use thiserror::Error;

use super::{
    LnsProposalDecisionEvent, LnsProposalDisposition, ObjectiveObservationCapture,
    OperatorVisitEvent, OperatorVisitParent,
};
use crate::{
    LnsOperatorAction, ObjectiveAttributionError, ObjectiveObservationRole,
    ObjectiveObservationValidationError, ValidatedObjectiveObservationContract,
    ValidatedObjectiveObservationSnapshot,
};

/// Typed proposal objective-evidence failure.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum LnsProposalObjectiveValidationError {
    /// A disabled run serialized objective evidence.
    #[error("disabled objective capture contains proposal objective evidence")]
    DisabledEvidence,
    /// An enabled proposal omitted or duplicated one required role.
    #[error("enabled proposal is missing an exact objective role binding")]
    MissingRoleBinding,
    /// A binding failed complete-ledger validation for its role score.
    #[error("invalid {role:?} objective binding: {source}")]
    InvalidBinding {
        /// Role being validated.
        role: ObjectiveObservationRole,
        /// Complete-ledger failure.
        source: ObjectiveObservationValidationError,
    },
    /// Candidate evidence was present without a candidate score.
    #[error("candidate objective binding has no candidate score")]
    MissingCandidateScore,
    /// Owned deltas existed without an exact producing action.
    #[error("owned objective deltas have no exact producing action")]
    MissingOperatorAction,
    /// Recomputing exact attribution failed.
    #[error(transparent)]
    Attribution(#[from] ObjectiveAttributionError),
    /// Serialized deltas differ from exact contract/action attribution.
    #[error("owned objective deltas differ from exact recomputed attribution")]
    DeltaMismatch,
}

pub(super) fn validate_proposals(
    capture: &ObjectiveObservationCapture,
    proposals: &[LnsProposalDecisionEvent],
    visits: &[OperatorVisitEvent],
) -> Result<(), LnsProposalObjectiveValidationError> {
    let ObjectiveObservationCapture::Enabled { contract } = capture else {
        return if proposals.iter().all(|proposal| {
            proposal.objective_bindings().is_empty() && proposal.owned_objective_deltas().is_empty()
        }) {
            Ok(())
        } else {
            Err(LnsProposalObjectiveValidationError::DisabledEvidence)
        };
    };
    let validated_contract = contract.clone().validate().map_err(|source| {
        LnsProposalObjectiveValidationError::InvalidBinding {
            role: ObjectiveObservationRole::Current,
            source,
        }
    })?;
    for proposal in proposals {
        validate_proposal(
            &validated_contract,
            proposal,
            exact_action(proposal, visits),
        )?;
    }
    Ok(())
}

fn validate_proposal(
    contract: &ValidatedObjectiveObservationContract,
    proposal: &LnsProposalDecisionEvent,
    action: Option<&LnsOperatorAction>,
) -> Result<(), LnsProposalObjectiveValidationError> {
    if matches!(
        proposal.evaluation,
        crate::TrialMeasurement::NotEvaluated | crate::TrialMeasurement::Refused(_)
    ) {
        return Ok(());
    }
    let current = binding(
        contract,
        proposal,
        ObjectiveObservationRole::Current,
        &proposal.current_score,
    )?;
    binding(
        contract,
        proposal,
        ObjectiveObservationRole::BestSoFar,
        &proposal.best_so_far_before_decision,
    )?;
    if proposal.disposition == LnsProposalDisposition::Stale {
        return if proposal.owned_objective_deltas().is_empty() {
            Ok(())
        } else {
            Err(LnsProposalObjectiveValidationError::DeltaMismatch)
        };
    }
    let candidate_score = proposal
        .candidate_score()
        .ok_or(LnsProposalObjectiveValidationError::MissingCandidateScore)?;
    let candidate = binding(
        contract,
        proposal,
        ObjectiveObservationRole::Candidate,
        candidate_score,
    )?;
    let expected = match action {
        Some(selected_action) => {
            crate::compute_owned_objective_deltas(contract, &current, &candidate, selected_action)?
        }
        None if proposal.owned_objective_deltas().is_empty() => Vec::new(),
        None => return Err(LnsProposalObjectiveValidationError::MissingOperatorAction),
    };
    if expected != proposal.owned_objective_deltas() {
        return Err(LnsProposalObjectiveValidationError::DeltaMismatch);
    }
    Ok(())
}

fn binding(
    contract: &ValidatedObjectiveObservationContract,
    proposal: &LnsProposalDecisionEvent,
    role: ObjectiveObservationRole,
    score: &crate::EvaluatedScore,
) -> Result<ValidatedObjectiveObservationSnapshot, LnsProposalObjectiveValidationError> {
    let binding = proposal
        .objective_bindings()
        .iter()
        .find(|binding| binding.role == role)
        .ok_or(LnsProposalObjectiveValidationError::MissingRoleBinding)?;
    contract
        .validate_binding(binding, score)
        .map_err(|source| LnsProposalObjectiveValidationError::InvalidBinding { role, source })
}

fn exact_action<'visits>(
    proposal: &LnsProposalDecisionEvent,
    visits: &'visits [OperatorVisitEvent],
) -> Option<&'visits LnsOperatorAction> {
    let producing = proposal.identity.producing_operator_visit.as_ref()?;
    visits
        .iter()
        .find(|visit| &visit.id == producing)
        .and_then(|visit| match &visit.parent {
            OperatorVisitParent::Neighborhood { action, .. } => Some(action.as_ref()),
            OperatorVisitParent::PreLns { .. } | OperatorVisitParent::ProposalRefinement { .. } => {
                None
            }
        })
}
