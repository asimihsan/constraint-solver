// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Caller-owned run-start state and configuration authority.

use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use super::{
    PREDECISION_DOMAIN_SCHEMA_VERSION, PredecisionCertificationError, PredecisionCoverageClass,
    PredecisionDomainDigest, PredecisionDomainDisposition, PredecisionDomainValidationError,
    PredecisionStateRef, ProofScope,
    certification::{certify_rows, claim_scope},
    count, digest,
};
use crate::{
    CanonicalIdentityDigest, CompletionOracle, OracleValidationContext,
    ValidatedCompletionCertificate,
};

#[path = "run_start/authority_decode.rs"]
mod authority_decode;

/// Pre-choice eligibility of one search configuration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PredecisionConfigurationEligibility {
    /// This configuration may be selected.
    Eligible,
    /// This configuration is present but unavailable in the pre-state.
    Ineligible {
        /// Stable domain-owned reason.
        reason: String,
    },
}

/// One search configuration in canonical pre-choice order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionConfigurationEntry {
    /// Gap-free canonical ordinal.
    pub canonical_ordinal: u64,
    /// Canonical effective-configuration identity.
    pub configuration_id: String,
    /// Eligibility known before selection.
    pub eligibility: PredecisionConfigurationEligibility,
}

impl PredecisionConfigurationEntry {
    /// Creates an eligible configuration row.
    #[must_use]
    pub fn eligible(canonical_ordinal: u64, configuration_id: impl Into<String>) -> Self {
        Self {
            canonical_ordinal,
            configuration_id: configuration_id.into(),
            eligibility: PredecisionConfigurationEligibility::Eligible,
        }
    }
}

/// Complete caller-supplied search-configuration domain at run start.
#[expect(
    clippy::partial_pub_fields,
    reason = "sealed digest remains private while domain payload fields are wire-visible"
)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionSearchConfigurationDomain {
    /// Envelope schema.
    pub schema_version: u32,
    /// Canonical state against which configuration eligibility was computed.
    pub state: PredecisionStateRef,
    /// Stable canonical-ordering identity.
    pub ordering_identity: String,
    /// Configuration rows in canonical order.
    pub entries: Vec<PredecisionConfigurationEntry>,
    /// Coverage and availability accounting.
    pub disposition: PredecisionDomainDisposition,
    digest: PredecisionDomainDigest,
}

#[derive(Deserialize)]
struct ConfigurationDomainWire {
    schema_version: u32,
    state: PredecisionStateRef,
    ordering_identity: String,
    entries: Vec<PredecisionConfigurationEntry>,
    disposition: PredecisionDomainDisposition,
    digest: PredecisionDomainDigest,
}

impl<'de> Deserialize<'de> for PredecisionSearchConfigurationDomain {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ConfigurationDomainWire::deserialize(deserializer)?;
        let domain = Self::seal(
            wire.state,
            wire.ordering_identity,
            wire.entries,
            wire.disposition,
        )
        .map_err(serde::de::Error::custom)?;
        if domain.schema_version != wire.schema_version || domain.digest != wire.digest {
            return Err(serde::de::Error::custom(
                "predecision configuration-domain wire digest or schema mismatch",
            ));
        }
        Ok(domain)
    }
}

impl PredecisionSearchConfigurationDomain {
    /// Returns the canonical pre-state bound to this domain.
    #[must_use]
    pub const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }

    /// Returns configuration rows in canonical order.
    #[must_use]
    pub fn entries(&self) -> &[PredecisionConfigurationEntry] {
        &self.entries
    }

    /// Certifies and seals the complete pre-choice configuration domain.
    pub fn certify_and_seal(
        oracle: &CompletionOracle,
        context: &OracleValidationContext,
        certificate: ValidatedCompletionCertificate,
        state: PredecisionStateRef,
        ordering_input: impl Into<String>,
        entries: Vec<PredecisionConfigurationEntry>,
    ) -> Result<Self, PredecisionCertificationError> {
        let ordering_identity = ordering_input.into();
        let scope = claim_scope(&certificate)?;
        let member_digest = Self::member_digest(&state, &ordering_identity, &entries)?;
        let mask_digest = digest(
            &entries
                .iter()
                .map(|entry| &entry.eligibility)
                .collect::<Vec<_>>(),
        )?;
        let metadata_digest = digest(&ordering_identity)?;
        let coverage = certify_rows(
            *oracle,
            context,
            certificate,
            state.clone(),
            scope,
            &entries,
            member_digest,
            mask_digest,
            metadata_digest,
        )?;
        Ok(Self::seal(
            state,
            ordering_identity,
            entries,
            PredecisionDomainDisposition::Certified {
                coverage: Box::new(coverage),
            },
        )?)
    }

    /// Computes the canonical configuration-member digest required by a
    /// completion-authority binding.
    fn member_digest(
        state: &PredecisionStateRef,
        ordering_identity: &str,
        entries: &[PredecisionConfigurationEntry],
    ) -> Result<PredecisionDomainDigest, PredecisionDomainValidationError> {
        digest(&(
            PREDECISION_DOMAIN_SCHEMA_VERSION,
            state,
            ordering_identity,
            entries,
        ))
    }

    /// Validates and seals a caller-owned pre-choice configuration domain.
    pub fn seal(
        state: PredecisionStateRef,
        ordering_identity: impl Into<String>,
        entries: Vec<PredecisionConfigurationEntry>,
        disposition: PredecisionDomainDisposition,
    ) -> Result<Self, PredecisionRunStartValidationError> {
        let mut domain = Self {
            schema_version: PREDECISION_DOMAIN_SCHEMA_VERSION,
            state,
            ordering_identity: ordering_identity.into(),
            entries,
            disposition,
            digest: PredecisionDomainDigest::from_bytes([0; 32]),
        };
        domain.validate_without_digest()?;
        domain.validate_authority_binding()?;
        domain.digest = digest(&(
            domain.schema_version,
            &domain.state,
            &domain.ordering_identity,
            &domain.entries,
            &domain.disposition,
        ))
        .map_err(PredecisionRunStartValidationError::Domain)?;
        Ok(domain)
    }

    /// Validates identity, canonical order, uniqueness, and disposition counts.
    pub fn validate(&self) -> Result<(), PredecisionRunStartValidationError> {
        self.validate_without_digest()?;
        self.validate_authority_binding()?;
        let expected = digest(&(
            self.schema_version,
            &self.state,
            &self.ordering_identity,
            &self.entries,
            &self.disposition,
        ))
        .map_err(PredecisionRunStartValidationError::Domain)?;
        if self.digest != expected {
            return Err(PredecisionRunStartValidationError::DigestMismatch);
        }
        Ok(())
    }

    /// Returns the sealed configuration-domain digest.
    #[must_use]
    pub const fn digest(&self) -> &PredecisionDomainDigest {
        &self.digest
    }

    fn validate_without_digest(&self) -> Result<(), PredecisionRunStartValidationError> {
        if self.schema_version != PREDECISION_DOMAIN_SCHEMA_VERSION {
            return Err(PredecisionRunStartValidationError::UnsupportedSchema {
                actual: self.schema_version,
            });
        }
        self.state.validate()?;
        if self.ordering_identity.trim().is_empty() {
            return Err(PredecisionRunStartValidationError::EmptyIdentity);
        }
        let mut ids = std::collections::BTreeSet::new();
        for (expected, entry) in self.entries.iter().enumerate() {
            if u64::try_from(expected).ok() != Some(entry.canonical_ordinal) {
                return Err(PredecisionRunStartValidationError::NonCanonicalOrder);
            }
            if entry.configuration_id.trim().is_empty()
                || !ids.insert(entry.configuration_id.as_str())
            {
                return Err(PredecisionRunStartValidationError::DuplicateOrEmptyConfiguration);
            }
            if let PredecisionConfigurationEligibility::Ineligible { reason } = &entry.eligibility
                && reason.trim().is_empty()
            {
                return Err(PredecisionRunStartValidationError::EmptyIdentity);
            }
        }
        self.disposition
            .validate_count(
                count(self.entries.len()).map_err(PredecisionRunStartValidationError::Domain)?,
            )
            .map_err(PredecisionRunStartValidationError::Domain)
    }

    fn validate_authority_binding(&self) -> Result<(), PredecisionRunStartValidationError> {
        let member_digest =
            Self::member_digest(&self.state, &self.ordering_identity, &self.entries)
                .map_err(PredecisionRunStartValidationError::Domain)?;
        let mask_digest = digest(
            &self
                .entries
                .iter()
                .map(|entry| &entry.eligibility)
                .collect::<Vec<_>>(),
        )
        .map_err(PredecisionRunStartValidationError::Domain)?;
        let metadata_digest =
            digest(&self.ordering_identity).map_err(PredecisionRunStartValidationError::Domain)?;
        let scope = match &self.disposition {
            super::PredecisionDomainDisposition::Certified { coverage } => coverage.scope().clone(),
            super::PredecisionDomainDisposition::Empty { .. }
            | super::PredecisionDomainDisposition::Unsupported { .. }
            | super::PredecisionDomainDisposition::Truncated { .. } => ProofScope::WholeManifest,
        };
        self.disposition
            .validate_coverage(
                &self.state,
                &scope,
                &member_digest,
                &mask_digest,
                &metadata_digest,
                count(self.entries.len()).map_err(PredecisionRunStartValidationError::Domain)?,
            )
            .map_err(PredecisionRunStartValidationError::Domain)
    }
}

/// Validated run-start authority retained outside the pre-choice event.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionRunStartAuthority {
    /// Canonical pre-state.
    pub state: PredecisionStateRef,
    /// Complete pre-choice search-configuration domain.
    pub configurations: PredecisionSearchConfigurationDomain,
}

impl PredecisionRunStartAuthority {
    /// Validates state equality and complete pre-choice configuration authority.
    pub fn validate(&self) -> Result<(), PredecisionRunStartValidationError> {
        self.state.validate()?;
        self.configurations.validate()?;
        if self.state != self.configurations.state {
            return Err(PredecisionRunStartValidationError::StateMismatch);
        }
        match &self.configurations.disposition {
            PredecisionDomainDisposition::Certified { coverage }
                if matches!(
                    coverage.class(),
                    PredecisionCoverageClass::FiniteExhaustive
                        | PredecisionCoverageClass::SymbolicExhaustive
                        | PredecisionCoverageClass::SymbolicInfeasible
                        | PredecisionCoverageClass::Aggregate
                ) => {}
            PredecisionDomainDisposition::Certified { .. }
            | PredecisionDomainDisposition::Empty { .. }
            | PredecisionDomainDisposition::Unsupported { .. }
            | PredecisionDomainDisposition::Truncated { .. } => {
                return Err(PredecisionRunStartValidationError::IncompleteCoverage);
            }
        }
        Ok(())
    }
}

/// Later join binding one selected eligible configuration to the sealed domain.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionConfigurationSelection {
    domain_digest: PredecisionDomainDigest,
    configuration_id: String,
    membership_proof: CanonicalIdentityDigest,
}

#[derive(Deserialize)]
struct ConfigurationSelectionWire {
    domain_digest: PredecisionDomainDigest,
    configuration_id: String,
    membership_proof: CanonicalIdentityDigest,
}

impl<'de> Deserialize<'de> for PredecisionConfigurationSelection {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ConfigurationSelectionWire::deserialize(deserializer)?;
        if wire.configuration_id.trim().is_empty()
            || wire.domain_digest.as_bytes().iter().all(|byte| *byte == 0)
            || wire.membership_proof.0.iter().all(|byte| *byte == 0)
        {
            return Err(serde::de::Error::custom(
                "predecision configuration selection contains an empty identity",
            ));
        }
        Ok(Self {
            domain_digest: wire.domain_digest,
            configuration_id: wire.configuration_id,
            membership_proof: wire.membership_proof,
        })
    }
}

impl PredecisionConfigurationSelection {
    /// Creates a validated selection join from the complete run-start domain.
    pub fn new(
        authority: &PredecisionRunStartAuthority,
        selected_configuration_id: impl Into<String>,
    ) -> Result<Self, PredecisionRunStartValidationError> {
        authority.validate()?;
        let configuration_id = selected_configuration_id.into();
        let selected = authority
            .configurations
            .entries
            .iter()
            .find(|entry| entry.configuration_id == configuration_id)
            .ok_or(PredecisionRunStartValidationError::SelectedConfigurationMissing)?;
        if !matches!(
            selected.eligibility,
            PredecisionConfigurationEligibility::Eligible
        ) {
            return Err(PredecisionRunStartValidationError::SelectedConfigurationIneligible);
        }
        let membership_proof = digest(&(authority.configurations.digest(), selected))
            .map_err(PredecisionRunStartValidationError::Domain)?;
        let bytes = membership_proof_bytes(&membership_proof);
        Ok(Self {
            domain_digest: authority.configurations.digest.clone(),
            configuration_id,
            membership_proof: CanonicalIdentityDigest(bytes),
        })
    }

    /// Validates this selection against the exact retained domain.
    pub fn validate_against(
        &self,
        domain: &PredecisionSearchConfigurationDomain,
    ) -> Result<(), PredecisionRunStartValidationError> {
        domain.validate()?;
        if self.domain_digest != *domain.digest() {
            return Err(PredecisionRunStartValidationError::SelectedConfigurationMissing);
        }
        let selected = domain
            .entries
            .iter()
            .find(|entry| entry.configuration_id == self.configuration_id)
            .ok_or(PredecisionRunStartValidationError::SelectedConfigurationMissing)?;
        if !matches!(
            selected.eligibility,
            PredecisionConfigurationEligibility::Eligible
        ) {
            return Err(PredecisionRunStartValidationError::SelectedConfigurationIneligible);
        }
        let expected = digest(&(domain.digest(), selected))
            .map_err(PredecisionRunStartValidationError::Domain)?;
        if self.membership_proof.0 != membership_proof_bytes(&expected) {
            return Err(PredecisionRunStartValidationError::DigestMismatch);
        }
        Ok(())
    }

    /// Returns the selected configuration identity.
    pub fn configuration_id(&self) -> &str {
        &self.configuration_id
    }

    /// Returns the pre-choice domain digest joined by this selection.
    pub const fn domain_digest(&self) -> &PredecisionDomainDigest {
        &self.domain_digest
    }

    /// Returns the opaque membership proof for this selected member.
    pub const fn membership_proof(&self) -> &CanonicalIdentityDigest {
        &self.membership_proof
    }
}

/// Invalid run-start state/configuration authority.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PredecisionRunStartValidationError {
    /// Unsupported envelope version.
    #[error("unsupported predecision run-start schema {actual}")]
    UnsupportedSchema {
        /// Supplied version.
        actual: u32,
    },
    /// State validation failed.
    #[error(transparent)]
    State(#[from] super::PredecisionStateRefValidationError),
    /// A required identity is blank.
    #[error("predecision run-start identity must not be empty")]
    EmptyIdentity,
    /// Rows are not in gap-free canonical order.
    #[error("predecision configurations are not in canonical order")]
    NonCanonicalOrder,
    /// Configuration identity is blank or duplicated.
    #[error("predecision configuration identity is empty or duplicated")]
    DuplicateOrEmptyConfiguration,
    /// Domain accounting does not match configuration rows.
    #[error("predecision configuration count accounting is inconsistent")]
    CountMismatch,
    /// Authority and domain reference different canonical pre-states.
    #[error("predecision run-start state does not match configuration-domain state")]
    StateMismatch,
    /// Selected configuration is not a domain member.
    #[error("selected configuration is absent from the supplied pre-choice domain")]
    SelectedConfigurationMissing,
    /// Selected configuration was declared ineligible before selection.
    #[error("selected configuration is ineligible in the supplied pre-choice domain")]
    SelectedConfigurationIneligible,
    /// Domain serialization or digest computation failed.
    #[error(transparent)]
    Domain(PredecisionDomainValidationError),
    /// Domain digest differs from its canonical payload.
    #[error("predecision configuration-domain digest does not match canonical payload")]
    DigestMismatch,
    /// Run-start configuration authority is not genuinely exhaustive.
    #[error("predecision run-start configuration coverage is not exhaustive")]
    IncompleteCoverage,
}

impl From<PredecisionDomainValidationError> for PredecisionRunStartValidationError {
    fn from(error: PredecisionDomainValidationError) -> Self {
        Self::Domain(error)
    }
}

const fn membership_proof_bytes(digest: &PredecisionDomainDigest) -> [u8; 32] {
    let mut bytes = [0; 32];
    bytes.copy_from_slice(digest.as_bytes());
    bytes
}
