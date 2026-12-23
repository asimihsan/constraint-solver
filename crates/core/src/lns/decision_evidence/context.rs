// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Caller-owned decision-evidence context contract.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    ObjectiveObservationContract, ObjectiveObservationValidationError,
    ValidatedObjectiveObservationContract,
};

/// Schema implemented by [`LnsDecisionEvidenceContext`].
pub const LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION: u32 = 2;

/// Whether a run emits exact normalized objective evidence.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveObservationCapture {
    /// Preserve the ordinary score-only LNS authority.
    #[default]
    Disabled,
    /// Capture against this immutable caller-owned contract.
    Enabled {
        /// Canonical objective catalog, participation, and ownership contract.
        contract: ObjectiveObservationContract,
    },
}

impl ObjectiveObservationCapture {
    pub(crate) const fn is_disabled(&self) -> bool {
        matches!(self, Self::Disabled)
    }
}

/// Caller-owned immutable identity for one observed run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsDecisionEvidenceContext {
    /// Context envelope version.
    pub schema_version: u32,
    /// Deterministic caller-owned run identity.
    pub run_id: String,
    /// Canonical effective-configuration identity or digest.
    pub effective_config_id: String,
    /// Explicit objective-observation capture contract.
    pub objective_observation: ObjectiveObservationCapture,
}

impl LnsDecisionEvidenceContext {
    /// Creates and validates decision-evidence context.
    pub fn new(
        run_id: impl Into<String>,
        effective_config_id: impl Into<String>,
    ) -> Result<Self, LnsDecisionEvidenceContextError> {
        let context = Self {
            schema_version: LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION,
            run_id: run_id.into(),
            effective_config_id: effective_config_id.into(),
            objective_observation: ObjectiveObservationCapture::Disabled,
        };
        context.validate()?;
        Ok(context)
    }

    /// Enables exact objective capture with a canonical validated contract.
    pub fn with_objective_observation_contract(
        mut self,
        contract: ObjectiveObservationContract,
    ) -> Result<Self, LnsDecisionEvidenceContextError> {
        contract.clone().validate()?;
        self.objective_observation = ObjectiveObservationCapture::Enabled { contract };
        Ok(self)
    }

    /// Returns the validated objective contract when capture is enabled.
    pub fn validated_objective_observation_contract(
        &self,
    ) -> Result<Option<ValidatedObjectiveObservationContract>, LnsDecisionEvidenceContextError>
    {
        match &self.objective_observation {
            ObjectiveObservationCapture::Disabled => Ok(None),
            ObjectiveObservationCapture::Enabled { contract } => {
                contract.clone().validate().map(Some).map_err(Into::into)
            }
        }
    }

    /// Validates before any domain mutation or RNG consumption.
    pub fn validate(&self) -> Result<(), LnsDecisionEvidenceContextError> {
        if self.schema_version != LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION {
            return Err(LnsDecisionEvidenceContextError::UnsupportedVersion {
                expected: LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION,
                actual: self.schema_version,
            });
        }
        if self.run_id.trim().is_empty() {
            return Err(LnsDecisionEvidenceContextError::MissingRunId);
        }
        if self.effective_config_id.trim().is_empty() {
            return Err(LnsDecisionEvidenceContextError::MissingEffectiveConfigId);
        }
        self.validated_objective_observation_contract()?;
        Ok(())
    }
}

/// Invalid caller-owned decision context.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum LnsDecisionEvidenceContextError {
    /// Unsupported context schema.
    #[error("unsupported decision-evidence context version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the caller.
        actual: u32,
    },
    /// Missing deterministic run identity.
    #[error("decision-evidence run identity must not be empty")]
    MissingRunId,
    /// Missing effective-configuration identity.
    #[error("decision-evidence effective-config identity must not be empty")]
    MissingEffectiveConfigId,
    /// Objective contract validation failed before execution.
    #[error(transparent)]
    ObjectiveObservation(#[from] ObjectiveObservationValidationError),
}
