// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Opaque canonical pre-state identity.

use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::{LnsStepDecisionIdentity, SearchStateVisitIdentity};

/// Current schema for [`PredecisionStateRef`].
pub const PREDECISION_STATE_REF_SCHEMA_VERSION: u32 = 1;

/// Digest of caller-owned canonical pre-state bytes.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct PredecisionPayloadDigest([u8; 32]);

impl PredecisionPayloadDigest {
    pub(crate) const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    const fn is_zero(&self) -> bool {
        let mut index = 0;
        while index < self.0.len() {
            if self.0[index] != 0 {
                return false;
            }
            index += 1;
        }
        true
    }
}

/// Opaque canonical pre-state identity supplied by the domain adapter.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionStateRef {
    schema_version: u32,
    canonical_payload_digest: PredecisionPayloadDigest,
    policy_id: String,
    prechoice_domain_id: String,
    visit: SearchStateVisitIdentity,
    coordinate: LnsStepDecisionIdentity,
}

#[derive(Deserialize)]
struct PredecisionStateRefWire {
    schema_version: u32,
    canonical_payload_digest: PredecisionPayloadDigest,
    policy_id: String,
    prechoice_domain_id: String,
    visit: SearchStateVisitIdentity,
    coordinate: LnsStepDecisionIdentity,
}

impl<'de> Deserialize<'de> for PredecisionStateRef {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = PredecisionStateRefWire::deserialize(deserializer)?;
        let reference = Self {
            schema_version: wire.schema_version,
            canonical_payload_digest: wire.canonical_payload_digest,
            policy_id: wire.policy_id,
            prechoice_domain_id: wire.prechoice_domain_id,
            visit: wire.visit,
            coordinate: wire.coordinate,
        };
        reference.validate().map_err(serde::de::Error::custom)?;
        Ok(reference)
    }
}

impl PredecisionStateRef {
    /// Creates a state reference by hashing exact caller-owned canonical bytes.
    pub fn from_canonical_bytes(
        canonical_payload: &[u8],
        policy_id: impl Into<String>,
        prechoice_domain_id: impl Into<String>,
        visit: SearchStateVisitIdentity,
        coordinate: LnsStepDecisionIdentity,
    ) -> Result<Self, PredecisionStateRefValidationError> {
        if canonical_payload.is_empty() {
            return Err(PredecisionStateRefValidationError::ZeroPayloadDigest);
        }
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"constraint-solver/predecision-state/v1");
        hasher.update(canonical_payload);
        let reference = Self {
            schema_version: PREDECISION_STATE_REF_SCHEMA_VERSION,
            canonical_payload_digest: PredecisionPayloadDigest::from_bytes(
                *hasher.finalize().as_bytes(),
            ),
            policy_id: policy_id.into(),
            prechoice_domain_id: prechoice_domain_id.into(),
            visit,
            coordinate,
        };
        reference.validate()?;
        Ok(reference)
    }

    /// Validates version, required identities, and run/visit continuity.
    pub fn validate(&self) -> Result<(), PredecisionStateRefValidationError> {
        if self.schema_version != PREDECISION_STATE_REF_SCHEMA_VERSION {
            return Err(PredecisionStateRefValidationError::UnsupportedSchema {
                actual: self.schema_version,
            });
        }
        if self.canonical_payload_digest.is_zero() {
            return Err(PredecisionStateRefValidationError::ZeroPayloadDigest);
        }
        if self.policy_id.trim().is_empty() {
            return Err(PredecisionStateRefValidationError::EmptyIdentity { field: "policy_id" });
        }
        if self.prechoice_domain_id.trim().is_empty() {
            return Err(PredecisionStateRefValidationError::EmptyIdentity {
                field: "prechoice_domain_id",
            });
        }
        if self.visit.run_id.trim().is_empty() || self.coordinate.run_id.trim().is_empty() {
            return Err(PredecisionStateRefValidationError::EmptyIdentity { field: "run_id" });
        }
        if self.visit.run_id != self.coordinate.run_id {
            return Err(PredecisionStateRefValidationError::RunMismatch);
        }
        Ok(())
    }

    /// Returns the exact policy identity.
    #[must_use]
    pub fn policy_id(&self) -> &str {
        &self.policy_id
    }

    /// Returns the pre-choice domain/policy identity, never a selected config.
    #[must_use]
    pub fn prechoice_domain_id(&self) -> &str {
        &self.prechoice_domain_id
    }

    /// Returns the searchable visit this state describes.
    #[must_use]
    pub const fn visit(&self) -> &SearchStateVisitIdentity {
        &self.visit
    }

    /// Returns the exact predecision coordinate.
    #[must_use]
    pub const fn coordinate(&self) -> &LnsStepDecisionIdentity {
        &self.coordinate
    }

    /// Returns a stable, domain-separated identity for the complete validated
    /// state reference, suitable for binding an oracle context.
    pub fn oracle_state_identity(&self) -> Result<String, PredecisionStateRefValidationError> {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"constraint-solver/predecision-oracle-state/v1");
        let bytes = serde_json::to_vec(self).map_err(|error| {
            PredecisionStateRefValidationError::Serialization {
                message: error.to_string(),
            }
        })?;
        hasher.update(&bytes);
        Ok(hasher.finalize().to_hex().to_string())
    }
}

pub(super) fn state_digest(
    state: &PredecisionStateRef,
) -> Result<super::PredecisionDomainDigest, super::PredecisionAuthorityValidationError> {
    let bytes = serde_json::to_vec(state).map_err(|error| {
        super::PredecisionAuthorityValidationError::Serialization {
            message: error.to_string(),
        }
    })?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"constraint-solver/predecision-state-ref/v1");
    hasher.update(&bytes);
    Ok(super::PredecisionDomainDigest::from_bytes(
        *hasher.finalize().as_bytes(),
    ))
}

/// Invalid opaque pre-state identity.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PredecisionStateRefValidationError {
    /// Unsupported envelope version.
    #[error("unsupported predecision state-ref schema {actual}")]
    UnsupportedSchema {
        /// Supplied version.
        actual: u32,
    },
    /// The payload digest cannot provide state authority.
    #[error("canonical predecision payload digest must not be zero")]
    ZeroPayloadDigest,
    /// A required identity is blank.
    #[error("predecision state identity `{field}` must not be empty")]
    EmptyIdentity {
        /// Invalid field.
        field: &'static str,
    },
    /// Visit and decision coordinate belong to different runs.
    #[error("predecision visit and coordinate run identities differ")]
    RunMismatch,
    /// Canonical state-reference serialization failed.
    #[error("failed to serialize predecision state reference: {message}")]
    Serialization {
        /// Serialization diagnostic.
        message: String,
    },
}
