// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Append-only records for domains that exist before a solver choice.

#![expect(missing_docs, reason = "wire record fields are self-describing")]

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    LnsOperatorAction, OperatorSelectionVisitKind, OperatorSelectionVisitOccurrence,
    PredecisionConfigurationSelection, PredecisionDomainDigest, PredecisionFactoredDomain,
    PredecisionProposalPool, PredecisionSearchConfigurationDomain, PredecisionStateRef,
};

use super::{DecisionRecordOrdinal, SearchStateVisitIdentity};

/// Wire version for predecision event records.
pub const PREDECISION_EVENT_SCHEMA_VERSION: u32 = 3;

/// Identity shared by every predecision record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionEventContext {
    /// Caller-owned execution run.
    pub run_id: String,
    /// Branch-local identity; siblings must not reuse this value.
    pub branch_id: String,
    /// Canonical parent record for this branch, when this is a child branch.
    pub parent_event_ordinal: Option<DecisionRecordOrdinal>,
    /// Search-state visit represented by the record.
    pub visit: SearchStateVisitIdentity,
    /// Applicable pre-choice policy identity.
    pub policy_id: String,
    /// Monotonic observer ordinal assigned at append time.
    pub observer_ordinal: u64,
}

impl PredecisionEventContext {
    pub(crate) fn validate(&self) -> Result<(), PredecisionEventValidationError> {
        if self.run_id.trim().is_empty()
            || self.branch_id.trim().is_empty()
            || self.policy_id.trim().is_empty()
            || self.visit.run_id != self.run_id
        {
            return Err(PredecisionEventValidationError::InvalidContext);
        }
        Ok(())
    }
}

/// Run-start configuration domain, before any configuration is selected.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionRunStartEvent {
    pub schema_version: u32,
    pub record_ordinal: DecisionRecordOrdinal,
    pub context: PredecisionEventContext,
    pub state: PredecisionStateRef,
    pub domain: PredecisionSearchConfigurationDomain,
}

/// Later join proving which eligible run-start configuration was selected.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionConfigurationSelectedEvent {
    pub schema_version: u32,
    pub record_ordinal: DecisionRecordOrdinal,
    pub context: PredecisionEventContext,
    pub state: PredecisionStateRef,
    pub domain_digest: PredecisionDomainDigest,
    pub effective_config_id: String,
    pub selection: PredecisionConfigurationSelection,
}

/// Operator actions and pre-choice eligibility before child invocation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionOperatorDomainEvent {
    pub schema_version: u32,
    pub record_ordinal: DecisionRecordOrdinal,
    pub context: PredecisionEventContext,
    pub state: PredecisionStateRef,
    pub effective_config_id: String,
    pub domain: crate::PredecisionOperatorDomain,
}

/// Factored neighborhood domain keyed by the selected action, before construction.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionNeighborhoodDomainEvent {
    pub schema_version: u32,
    pub record_ordinal: DecisionRecordOrdinal,
    pub context: PredecisionEventContext,
    pub state: PredecisionStateRef,
    pub effective_config_id: String,
    pub selected_action: LnsOperatorAction,
    /// Exact selector invocation occurrence that requested this domain.
    pub occurrence: OperatorSelectionVisitOccurrence,
    pub domain: PredecisionFactoredDomain,
}

/// Factored repair-subproblem domain, before backend solving.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionRepairDomainEvent {
    pub schema_version: u32,
    pub record_ordinal: DecisionRecordOrdinal,
    pub context: PredecisionEventContext,
    pub state: PredecisionStateRef,
    pub effective_config_id: String,
    pub selected_action: LnsOperatorAction,
    /// Canonical digest of the exact neighborhood and repair subproblem request.
    pub request_digest: [u8; 32],
    pub domain: PredecisionFactoredDomain,
}

/// Complete bounded proposal pool immediately before ranking.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionProposalPoolEvent {
    pub schema_version: u32,
    pub record_ordinal: DecisionRecordOrdinal,
    pub context: PredecisionEventContext,
    pub state: PredecisionStateRef,
    pub effective_config_id: String,
    pub selected_action: LnsOperatorAction,
    pub pool: PredecisionProposalPool,
}

/// One append-only predecision record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "record", rename_all = "kebab-case")]
pub enum LnsPredecisionEvent {
    RunStart(Box<PredecisionRunStartEvent>),
    ConfigurationSelected(Box<PredecisionConfigurationSelectedEvent>),
    OperatorDomain(Box<PredecisionOperatorDomainEvent>),
    NeighborhoodDomain(Box<PredecisionNeighborhoodDomainEvent>),
    RepairDomain(Box<PredecisionRepairDomainEvent>),
    ProposalPool(Box<PredecisionProposalPoolEvent>),
}

impl LnsPredecisionEvent {
    pub(crate) const fn record_ordinal(&self) -> DecisionRecordOrdinal {
        match self {
            Self::RunStart(record) => record.record_ordinal,
            Self::ConfigurationSelected(record) => record.record_ordinal,
            Self::OperatorDomain(record) => record.record_ordinal,
            Self::NeighborhoodDomain(record) => record.record_ordinal,
            Self::RepairDomain(record) => record.record_ordinal,
            Self::ProposalPool(record) => record.record_ordinal,
        }
    }

    pub(crate) fn set_record_ordinal(&mut self, ordinal: DecisionRecordOrdinal) {
        match self {
            Self::RunStart(record) => record.record_ordinal = ordinal,
            Self::ConfigurationSelected(record) => record.record_ordinal = ordinal,
            Self::OperatorDomain(record) => record.record_ordinal = ordinal,
            Self::NeighborhoodDomain(record) => record.record_ordinal = ordinal,
            Self::RepairDomain(record) => record.record_ordinal = ordinal,
            Self::ProposalPool(record) => record.record_ordinal = ordinal,
        }
    }

    pub(crate) fn context(&self) -> &PredecisionEventContext {
        match self {
            Self::RunStart(record) => &record.context,
            Self::ConfigurationSelected(record) => &record.context,
            Self::OperatorDomain(record) => &record.context,
            Self::NeighborhoodDomain(record) => &record.context,
            Self::RepairDomain(record) => &record.context,
            Self::ProposalPool(record) => &record.context,
        }
    }

    #[expect(clippy::too_many_lines, reason = "closed event-family validation")]
    pub(crate) fn validate(&self) -> Result<(), PredecisionEventValidationError> {
        let schema_version = match self {
            Self::RunStart(record) => record.schema_version,
            Self::ConfigurationSelected(record) => record.schema_version,
            Self::OperatorDomain(record) => record.schema_version,
            Self::NeighborhoodDomain(record) => record.schema_version,
            Self::RepairDomain(record) => record.schema_version,
            Self::ProposalPool(record) => record.schema_version,
        };
        if schema_version != PREDECISION_EVENT_SCHEMA_VERSION {
            return Err(PredecisionEventValidationError::UnsupportedSchema {
                actual: schema_version,
            });
        }
        let context = self.context();
        context.validate()?;
        if context
            .parent_event_ordinal
            .is_some_and(|parent| parent >= self.record_ordinal())
        {
            return Err(PredecisionEventValidationError::InvalidContext);
        }
        let state_policy = match self {
            Self::RunStart(record) => record.state.policy_id(),
            Self::ConfigurationSelected(record) => record.state.policy_id(),
            Self::OperatorDomain(record) => record.state.policy_id(),
            Self::NeighborhoodDomain(record) => record.state.policy_id(),
            Self::RepairDomain(record) => record.state.policy_id(),
            Self::ProposalPool(record) => record.state.policy_id(),
        };
        if context.policy_id != state_policy {
            return Err(PredecisionEventValidationError::InvalidContext);
        }
        if let Self::NeighborhoodDomain(record) = self {
            let occurrence_valid = match record.occurrence.kind {
                OperatorSelectionVisitKind::Selected => record.occurrence.sweep_round.is_none(),
                OperatorSelectionVisitKind::Sweep => record.occurrence.sweep_round.is_some(),
            };
            if !occurrence_valid {
                return Err(PredecisionEventValidationError::InvalidContext);
            }
        }
        match self {
            Self::RunStart(record) => {
                record
                    .state
                    .validate()
                    .map_err(PredecisionEventValidationError::State)?;
                record
                    .domain
                    .validate()
                    .map_err(PredecisionEventValidationError::ConfigurationDomain)?;
                if record.state != *record.domain.state() {
                    return Err(PredecisionEventValidationError::StateMismatch);
                }
                if record.state.visit() != &context.visit {
                    return Err(PredecisionEventValidationError::VisitMismatch);
                }
            }
            Self::ConfigurationSelected(record) => {
                record
                    .state
                    .validate()
                    .map_err(PredecisionEventValidationError::State)?;
                if record.effective_config_id.trim().is_empty()
                    || record
                        .domain_digest
                        .as_bytes()
                        .iter()
                        .all(|byte| *byte == 0)
                    || record.selection.configuration_id() != record.effective_config_id
                    || record.selection.domain_digest() != &record.domain_digest
                {
                    return Err(PredecisionEventValidationError::InvalidSelection);
                }
                if record.state.visit() != &context.visit {
                    return Err(PredecisionEventValidationError::VisitMismatch);
                }
            }
            Self::OperatorDomain(record) => {
                if record.effective_config_id.trim().is_empty() {
                    return Err(PredecisionEventValidationError::InvalidSelection);
                }
                record
                    .state
                    .validate()
                    .map_err(PredecisionEventValidationError::State)?;
                record
                    .domain
                    .validate()
                    .map_err(PredecisionEventValidationError::Domain)?;
                if record.state != *record.domain.state() {
                    return Err(PredecisionEventValidationError::StateMismatch);
                }
                if record.state.visit() != &context.visit {
                    return Err(PredecisionEventValidationError::VisitMismatch);
                }
            }
            Self::NeighborhoodDomain(record) => {
                if record.effective_config_id.trim().is_empty() {
                    return Err(PredecisionEventValidationError::InvalidSelection);
                }
                record
                    .state
                    .validate()
                    .map_err(PredecisionEventValidationError::State)?;
                record
                    .domain
                    .validate()
                    .map_err(PredecisionEventValidationError::Domain)?;
                if record.state != record.domain.state
                    || record.selected_action != record.domain.selected_action
                {
                    return Err(PredecisionEventValidationError::ActionMismatch);
                }
                if record.state.visit() != &context.visit {
                    return Err(PredecisionEventValidationError::VisitMismatch);
                }
            }
            Self::RepairDomain(record) => {
                if record.effective_config_id.trim().is_empty() {
                    return Err(PredecisionEventValidationError::InvalidSelection);
                }
                record
                    .state
                    .validate()
                    .map_err(PredecisionEventValidationError::State)?;
                record
                    .domain
                    .validate()
                    .map_err(PredecisionEventValidationError::Domain)?;
                if record.state != record.domain.state
                    || record.selected_action != record.domain.selected_action
                {
                    return Err(PredecisionEventValidationError::ActionMismatch);
                }
                if record.request_digest == [0; 32] {
                    return Err(PredecisionEventValidationError::InvalidRequestDigest);
                }
                if record.state.visit() != &context.visit {
                    return Err(PredecisionEventValidationError::VisitMismatch);
                }
            }
            Self::ProposalPool(record) => {
                if record.effective_config_id.trim().is_empty() {
                    return Err(PredecisionEventValidationError::InvalidSelection);
                }
                record
                    .state
                    .validate()
                    .map_err(PredecisionEventValidationError::State)?;
                record
                    .pool
                    .validate()
                    .map_err(PredecisionEventValidationError::Domain)?;
                if record.state != record.pool.state {
                    return Err(PredecisionEventValidationError::StateMismatch);
                }
                if record.state.visit() != &context.visit {
                    return Err(PredecisionEventValidationError::VisitMismatch);
                }
            }
        }
        Ok(())
    }
}

/// Fail-closed validation errors for predecision event records.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PredecisionEventValidationError {
    #[error("unsupported predecision event schema {actual}")]
    UnsupportedSchema { actual: u32 },
    #[error("predecision event context is invalid")]
    InvalidContext,
    #[error("predecision event state is invalid: {0}")]
    State(crate::PredecisionStateRefValidationError),
    #[error("predecision event domain is invalid: {0}")]
    Domain(crate::PredecisionDomainValidationError),
    #[error("predecision configuration domain is invalid: {0}")]
    ConfigurationDomain(crate::PredecisionRunStartValidationError),
    #[error("predecision event state does not match its domain")]
    StateMismatch,
    #[error("predecision event selected action does not match its domain")]
    ActionMismatch,
    #[error("predecision configuration selection join is invalid")]
    InvalidSelection,
    #[error("predecision repair request digest is invalid")]
    InvalidRequestDigest,
    #[error("predecision event visit does not match its state reference")]
    VisitMismatch,
}
