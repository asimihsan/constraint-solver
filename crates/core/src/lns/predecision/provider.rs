// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Pure provider capabilities with typed, request-bound responses.

#![expect(
    missing_docs,
    reason = "request wire accessors are documented by the contract module"
)]

use serde::Serialize;

use super::{
    PredecisionDomainDigest, PredecisionFactoredDomain, PredecisionOperatorDomain,
    PredecisionRunStartAuthority, PredecisionStateRef,
    provider_digest::{request_digest, typed_digest},
};
use crate::{LnsOperatorAction, LnsStepDecisionIdentity, Neighborhood, RepairSubproblem};
use crate::{
    OperatorSelectionVisitKind, OperatorSelectionVisitOccurrence, SearchStateVisitIdentity,
};

#[path = "provider/proposal_pool.rs"]
mod proposal_pool;
pub use proposal_pool::{PredecisionProposalPoolProjection, PredecisionProposalPoolRequest};

#[path = "provider_facades.rs"]
mod provider_facades;
pub use provider_facades::{
    PredecisionNeighborhoodDomainProvider, PredecisionOperatorDomainProvider,
    PredecisionProposalPoolProvider, PredecisionRepairDomainProvider, PredecisionStateProvider,
    UnsupportedPredecisionProvider,
};

/// Typed request for authoritative post-step state identity.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionStateRequest {
    visit: SearchStateVisitIdentity,
    coordinate: LnsStepDecisionIdentity,
    policy_id: String,
    prechoice_domain_id: String,
}

impl PredecisionStateRequest {
    /// Creates a visit-qualified state request without accepting a state digest.
    pub fn new(
        visit: SearchStateVisitIdentity,
        coordinate: LnsStepDecisionIdentity,
        policy_id: impl Into<String>,
        prechoice_domain_id: impl Into<String>,
    ) -> Result<Self, PredecisionProviderRequestError> {
        let policy_identity = policy_id.into();
        let domain_identity = prechoice_domain_id.into();
        if visit.run_id.trim().is_empty()
            || coordinate.run_id.trim().is_empty()
            || visit.run_id != coordinate.run_id
            || policy_identity.trim().is_empty()
            || domain_identity.trim().is_empty()
        {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(Self {
            visit,
            coordinate,
            policy_id: policy_identity,
            prechoice_domain_id: domain_identity,
        })
    }

    fn validate(&self) -> Result<(), PredecisionProviderRequestError> {
        if self.visit.run_id.trim().is_empty()
            || self.coordinate.run_id.trim().is_empty()
            || self.visit.run_id != self.coordinate.run_id
            || self.policy_id.trim().is_empty()
            || self.prechoice_domain_id.trim().is_empty()
        {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(())
    }

    #[must_use]
    pub const fn visit(&self) -> &SearchStateVisitIdentity {
        &self.visit
    }

    #[must_use]
    pub const fn coordinate(&self) -> &LnsStepDecisionIdentity {
        &self.coordinate
    }

    #[must_use]
    pub fn policy_id(&self) -> &str {
        &self.policy_id
    }

    #[must_use]
    pub fn prechoice_domain_id(&self) -> &str {
        &self.prechoice_domain_id
    }
}

/// Typed identity for a run-start request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionRunStartRequest {
    state: PredecisionStateRef,
}

impl PredecisionRunStartRequest {
    pub fn new(state: PredecisionStateRef) -> Result<Self, PredecisionProviderRequestError> {
        state
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)?;
        Ok(Self { state })
    }
    pub const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }

    fn validate(&self) -> Result<(), PredecisionProviderRequestError> {
        self.state
            .validate()
            .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)
    }
}

/// Typed identity for a configured operator-domain request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionOperatorDomainRequest {
    state: PredecisionStateRef,
    coordinate: LnsStepDecisionIdentity,
    configured_actions: Vec<LnsOperatorAction>,
}

impl PredecisionOperatorDomainRequest {
    pub fn new(
        state: PredecisionStateRef,
        coordinate: LnsStepDecisionIdentity,
        configured_actions: Vec<LnsOperatorAction>,
    ) -> Result<Self, PredecisionProviderRequestError> {
        validate_coordinate(&state, &coordinate)?;
        let mut operator_ids = std::collections::BTreeSet::new();
        if configured_actions.iter().any(|action| {
            action.operator_id.as_str().trim().is_empty()
                || !operator_ids.insert(action.operator_id.clone())
        }) {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(Self {
            state,
            coordinate,
            configured_actions,
        })
    }
    pub const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }
    pub const fn coordinate(&self) -> &LnsStepDecisionIdentity {
        &self.coordinate
    }
    pub fn configured_actions(&self) -> &[LnsOperatorAction] {
        &self.configured_actions
    }

    fn validate(&self) -> Result<(), PredecisionProviderRequestError> {
        validate_coordinate(&self.state, &self.coordinate)?;
        let mut operator_ids = std::collections::BTreeSet::new();
        if self.configured_actions.iter().any(|action| {
            action.operator_id.as_str().trim().is_empty()
                || !operator_ids.insert(action.operator_id.clone())
        }) {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(())
    }
}

/// Typed identity for a selected-action neighborhood-domain request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionNeighborhoodDomainRequest {
    state: PredecisionStateRef,
    selected_action: LnsOperatorAction,
    coordinate: LnsStepDecisionIdentity,
    occurrence: OperatorSelectionVisitOccurrence,
}

impl PredecisionNeighborhoodDomainRequest {
    pub fn new(
        state: PredecisionStateRef,
        selected_action: LnsOperatorAction,
        coordinate: LnsStepDecisionIdentity,
    ) -> Result<Self, PredecisionProviderRequestError> {
        Self::new_with_occurrence(
            state,
            selected_action,
            coordinate,
            OperatorSelectionVisitOccurrence {
                kind: OperatorSelectionVisitKind::Selected,
                selection_ordinal: 0,
                sweep_round: None,
                record_index: 0,
            },
        )
    }

    pub fn new_with_occurrence(
        state: PredecisionStateRef,
        selected_action: LnsOperatorAction,
        coordinate: LnsStepDecisionIdentity,
        occurrence: OperatorSelectionVisitOccurrence,
    ) -> Result<Self, PredecisionProviderRequestError> {
        validate_coordinate(&state, &coordinate)?;
        if selected_action.operator_id.as_str().trim().is_empty() {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(Self {
            state,
            selected_action,
            coordinate,
            occurrence,
        })
    }
    pub const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }
    pub const fn selected_action(&self) -> &LnsOperatorAction {
        &self.selected_action
    }
    pub const fn coordinate(&self) -> &LnsStepDecisionIdentity {
        &self.coordinate
    }

    #[must_use]
    pub const fn occurrence(&self) -> &OperatorSelectionVisitOccurrence {
        &self.occurrence
    }

    fn validate(&self) -> Result<(), PredecisionProviderRequestError> {
        validate_coordinate(&self.state, &self.coordinate)?;
        if self.selected_action.operator_id.as_str().trim().is_empty() {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        let valid_occurrence = match self.occurrence.kind {
            OperatorSelectionVisitKind::Selected => self.occurrence.sweep_round.is_none(),
            OperatorSelectionVisitKind::Sweep => self.occurrence.sweep_round.is_some(),
        };
        if !valid_occurrence {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(())
    }
}

/// Typed repair-domain request; identities are derived from typed values.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionRepairDomainRequest {
    state: PredecisionStateRef,
    selected_action: LnsOperatorAction,
    coordinate: LnsStepDecisionIdentity,
    neighborhood_digest: PredecisionDomainDigest,
    subproblem_digest: PredecisionDomainDigest,
}

impl PredecisionRepairDomainRequest {
    pub fn new(
        state: PredecisionStateRef,
        selected_action: LnsOperatorAction,
        coordinate: LnsStepDecisionIdentity,
        neighborhood: &Neighborhood,
        subproblem: &RepairSubproblem,
    ) -> Result<Self, PredecisionProviderRequestError> {
        validate_coordinate(&state, &coordinate)?;
        if selected_action.operator_id.as_str().trim().is_empty() {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(Self {
            state,
            selected_action,
            coordinate,
            neighborhood_digest: typed_digest(neighborhood)?,
            subproblem_digest: typed_digest(subproblem)?,
        })
    }

    #[must_use]
    pub const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }

    #[must_use]
    pub const fn selected_action(&self) -> &LnsOperatorAction {
        &self.selected_action
    }

    #[must_use]
    pub const fn coordinate(&self) -> &LnsStepDecisionIdentity {
        &self.coordinate
    }

    #[must_use]
    pub const fn neighborhood_digest(&self) -> &PredecisionDomainDigest {
        &self.neighborhood_digest
    }

    #[must_use]
    pub const fn subproblem_digest(&self) -> &PredecisionDomainDigest {
        &self.subproblem_digest
    }

    /// Returns the canonical digest binding this exact repair request.
    pub fn canonical_digest(&self) -> Result<[u8; 32], PredecisionProviderRequestError> {
        request_digest(self)
    }

    fn validate(&self) -> Result<(), PredecisionProviderRequestError> {
        validate_coordinate(&self.state, &self.coordinate)?;
        if self.selected_action.operator_id.as_str().trim().is_empty() {
            return Err(PredecisionProviderRequestError::InvalidRequest);
        }
        Ok(())
    }
}

fn validate_coordinate(
    state: &PredecisionStateRef,
    coordinate: &LnsStepDecisionIdentity,
) -> Result<(), PredecisionProviderRequestError> {
    state
        .validate()
        .map_err(|_error| PredecisionProviderRequestError::InvalidRequest)?;
    if state.coordinate() != coordinate || state.visit().run_id != coordinate.run_id {
        return Err(PredecisionProviderRequestError::InvalidRequest);
    }
    Ok(())
}

fn neighborhood_digest(
    neighborhood: &Neighborhood,
) -> Result<PredecisionDomainDigest, PredecisionProviderRequestError> {
    typed_digest(neighborhood)
}

fn subproblem_digest(
    subproblem: &RepairSubproblem,
) -> Result<PredecisionDomainDigest, PredecisionProviderRequestError> {
    typed_digest(subproblem)
}

#[path = "provider/result.rs"]
mod result;
pub use result::{PredecisionProviderRequestError, PredecisionProviderResult};
