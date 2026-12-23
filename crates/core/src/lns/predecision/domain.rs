// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Versioned predecision domain values.

use super::{
    PredecisionCertificationError, PredecisionDomainDisposition, PredecisionDomainValidationError,
    PredecisionOperatorEntry, PredecisionStateRef, ProofScope,
    certification::{certify_rows, claim_scope},
    count, digest, validate_envelope, validate_ordinals,
    validation::validate_action,
};
use crate::{
    CompletionOracle, ExhaustivenessManifest, LnsOperatorAction, ManifestClassification,
    OracleValidationContext, ValidatedCompletionCertificate,
};
use serde::{Deserialize, Deserializer, Serialize};
/// Current schema for predecision domain envelopes.
pub const PREDECISION_DOMAIN_SCHEMA_VERSION: u32 = 3;

/// Why a provider cannot authoritatively describe a predecision domain.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PredecisionUnsupportedReason {
    /// The selector or domain adapter did not implement the pure capability.
    CapabilityUnavailable,
    /// The backend cannot expose a backend-neutral domain.
    BackendEvidenceUnavailable,
}

/// Digest of a validated predecision domain envelope.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PredecisionDomainDigest([u8; 32]);

impl PredecisionDomainDigest {
    pub(crate) const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Returns the fixed-width digest bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Exact configured operator domain before one selection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionOperatorDomain {
    schema_version: u32,
    state: PredecisionStateRef,
    ordering_identity: String,
    entries: Vec<PredecisionOperatorEntry>,
    disposition: PredecisionDomainDisposition,
    digest: PredecisionDomainDigest,
}

#[derive(Deserialize)]
struct OperatorDomainWire {
    schema_version: u32,
    state: PredecisionStateRef,
    ordering_identity: String,
    entries: Vec<PredecisionOperatorEntry>,
    disposition: PredecisionDomainDisposition,
    digest: PredecisionDomainDigest,
}

impl<'de> Deserialize<'de> for PredecisionOperatorDomain {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = OperatorDomainWire::deserialize(deserializer)?;
        let domain = Self::seal(
            wire.state,
            wire.ordering_identity,
            wire.entries,
            wire.disposition,
        )
        .map_err(serde::de::Error::custom)?;
        if domain.schema_version != wire.schema_version || domain.digest != wire.digest {
            return Err(serde::de::Error::custom(
                "predecision operator-domain wire digest or schema mismatch",
            ));
        }
        Ok(domain)
    }
}

impl PredecisionOperatorDomain {
    /// Returns the canonical pre-state bound to this domain.
    #[must_use]
    pub const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }

    /// Certifies and seals an operator domain using oracle-owned projection proof.
    pub fn certify_and_seal(
        oracle: &CompletionOracle,
        context: &OracleValidationContext,
        certificate: ValidatedCompletionCertificate,
        state: PredecisionStateRef,
        ordering_input: impl Into<String>,
        entries: Vec<PredecisionOperatorEntry>,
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

    /// Computes the canonical member digest required when binding completion
    /// authority before sealing this domain.
    fn member_digest(
        state: &PredecisionStateRef,
        ordering_identity: &str,
        entries: &[PredecisionOperatorEntry],
    ) -> Result<PredecisionDomainDigest, PredecisionDomainValidationError> {
        digest(&(
            PREDECISION_DOMAIN_SCHEMA_VERSION,
            state,
            ordering_identity,
            entries,
        ))
    }

    /// Validates and seals an operator domain in caller-declared canonical order.
    pub fn seal(
        state: PredecisionStateRef,
        ordering_identity: impl Into<String>,
        entries: Vec<PredecisionOperatorEntry>,
        disposition: PredecisionDomainDisposition,
    ) -> Result<Self, PredecisionDomainValidationError> {
        let mut domain = Self {
            schema_version: PREDECISION_DOMAIN_SCHEMA_VERSION,
            state,
            ordering_identity: ordering_identity.into(),
            entries,
            disposition,
            digest: PredecisionDomainDigest([0; 32]),
        };
        domain.validate_without_digest()?;
        domain.validate_authority_binding()?;
        domain.digest = domain.computed_digest()?;
        Ok(domain)
    }

    /// Revalidates a decoded envelope and its canonical digest.
    pub fn validate(&self) -> Result<(), PredecisionDomainValidationError> {
        self.validate_without_digest()?;
        self.validate_authority_binding()?;
        if self.digest != self.computed_digest()? {
            return Err(PredecisionDomainValidationError::DigestMismatch);
        }
        Ok(())
    }

    /// Returns rows in canonical order.
    #[must_use]
    pub fn entries(&self) -> &[PredecisionOperatorEntry] {
        &self.entries
    }

    /// Revalidates this domain against an exact operator request identity.
    pub fn validate_for_request(
        &self,
        state: &PredecisionStateRef,
        coordinate: &crate::LnsStepDecisionIdentity,
    ) -> Result<(), PredecisionDomainValidationError> {
        self.validate()?;
        if &self.state != state || self.state.coordinate() != coordinate {
            return Err(PredecisionDomainValidationError::RequestKeyMismatch);
        }
        Ok(())
    }

    /// Returns the sealed disposition.
    #[must_use]
    pub const fn disposition(&self) -> &PredecisionDomainDisposition {
        &self.disposition
    }

    fn validate_without_digest(&self) -> Result<(), PredecisionDomainValidationError> {
        validate_envelope(self.schema_version, &self.state, &self.ordering_identity)?;
        validate_ordinals(self.entries.iter().map(|entry| entry.canonical_ordinal))?;
        let mut ids = std::collections::BTreeSet::new();
        for entry in &self.entries {
            validate_action(&entry.action)?;
            if !ids.insert(entry.action.operator_id.clone()) {
                return Err(PredecisionDomainValidationError::DuplicateMember);
            }
        }
        self.disposition.validate_count(count(self.entries.len())?)
    }

    fn computed_digest(&self) -> Result<PredecisionDomainDigest, PredecisionDomainValidationError> {
        digest(&(
            self.schema_version,
            &self.state,
            &self.ordering_identity,
            &self.entries,
            &self.disposition,
        ))
    }

    fn validate_authority_binding(&self) -> Result<(), PredecisionDomainValidationError> {
        let member_digest =
            Self::member_digest(&self.state, &self.ordering_identity, &self.entries)?;
        let mask_digest = digest(
            &self
                .entries
                .iter()
                .map(|entry| &entry.eligibility)
                .collect::<Vec<_>>(),
        )?;
        let metadata_digest = digest(&self.ordering_identity)?;
        let scope = match &self.disposition {
            PredecisionDomainDisposition::Certified { coverage } => coverage.scope().clone(),
            PredecisionDomainDisposition::Empty { .. }
            | PredecisionDomainDisposition::Unsupported { .. }
            | PredecisionDomainDisposition::Truncated { .. } => ProofScope::WholeManifest,
        };
        self.disposition.validate_coverage(
            &self.state,
            &scope,
            &member_digest,
            &mask_digest,
            &metadata_digest,
            count(self.entries.len())?,
        )
    }
}

/// One finite symbolic/factored variable without a Cartesian product.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionFactoredVariable {
    /// Manifest dimension that owns this local variable identity.
    pub dimension_id: String,
    /// Stable variable identity.
    pub variable_id: String,
    /// Values in canonical order.
    pub values: Vec<String>,
}

/// Dimension-qualified reference to one factored variable.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct PredecisionFactoredVariableRef {
    /// Manifest dimension that owns the variable.
    pub dimension_id: String,
    /// Variable identity local to that dimension.
    pub variable_id: String,
}

/// One domain-owned factored parameter.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionFactoredParameter {
    /// Stable parameter identity.
    pub parameter_id: String,
    /// Canonical caller-owned value.
    pub canonical_value: String,
}

/// One domain-owned hard constraint in a factored domain.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionHardConstraint {
    /// Stable constraint identity.
    pub constraint_id: String,
    /// Canonically ordered involved variable IDs.
    pub variables: Vec<PredecisionFactoredVariableRef>,
}

/// Factored neighborhood/repair domain, preserving manifest authority.
#[expect(
    clippy::partial_pub_fields,
    reason = "sealed digest remains private while domain payload fields are wire-visible"
)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionFactoredDomain {
    /// Envelope schema.
    pub schema_version: u32,
    /// Exact pre-state.
    pub state: PredecisionStateRef,
    /// Selected operator key for which this domain was constructed.
    pub selected_action: LnsOperatorAction,
    /// Exhaustiveness manifest supplied by the domain.
    pub manifest: ExhaustivenessManifest,
    /// Classification derived by validating the manifest.
    pub classification: ManifestClassification,
    /// Variables remain factored.
    pub variables: Vec<PredecisionFactoredVariable>,
    /// Domain parameters.
    pub parameters: Vec<PredecisionFactoredParameter>,
    /// Hard constraints.
    pub hard_constraints: Vec<PredecisionHardConstraint>,
    /// Coverage and availability.
    pub disposition: PredecisionDomainDisposition,
    /// Number of retained action projections represented by the factored proof.
    pub retained_action_count: u64,
    digest: PredecisionDomainDigest,
}

#[derive(Deserialize)]
struct FactoredDomainWire {
    schema_version: u32,
    state: PredecisionStateRef,
    selected_action: LnsOperatorAction,
    manifest: ExhaustivenessManifest,
    classification: ManifestClassification,
    variables: Vec<PredecisionFactoredVariable>,
    parameters: Vec<PredecisionFactoredParameter>,
    hard_constraints: Vec<PredecisionHardConstraint>,
    disposition: PredecisionDomainDisposition,
    retained_action_count: u64,
    digest: PredecisionDomainDigest,
}

impl<'de> Deserialize<'de> for PredecisionFactoredDomain {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = FactoredDomainWire::deserialize(deserializer)?;
        let domain = Self::seal(
            wire.state,
            wire.selected_action,
            wire.manifest,
            wire.classification,
            wire.variables,
            wire.parameters,
            wire.hard_constraints,
            wire.disposition,
            wire.retained_action_count,
        )
        .map_err(serde::de::Error::custom)?;
        if domain.schema_version != wire.schema_version || domain.digest != wire.digest {
            return Err(serde::de::Error::custom(
                "predecision factored-domain wire digest or schema mismatch",
            ));
        }
        Ok(domain)
    }
}

impl PredecisionFactoredDomain {
    /// Computes the canonical retained-member/projection digest for a
    /// selected-action factored domain.
    #[expect(
        clippy::too_many_arguments,
        reason = "digest preimage mirrors the sealed payload"
    )]
    pub(super) fn member_digest(
        state: &PredecisionStateRef,
        selected_action: &LnsOperatorAction,
        manifest: &ExhaustivenessManifest,
        classification: &ManifestClassification,
        variables: &[PredecisionFactoredVariable],
        parameters: &[PredecisionFactoredParameter],
        hard_constraints: &[PredecisionHardConstraint],
        retained_action_count: u64,
    ) -> Result<PredecisionDomainDigest, PredecisionDomainValidationError> {
        digest(&(
            PREDECISION_DOMAIN_SCHEMA_VERSION,
            state,
            selected_action,
            manifest,
            classification,
            variables,
            parameters,
            hard_constraints,
            retained_action_count,
        ))
    }

    /// Validates and seals a factored domain.
    #[expect(
        clippy::too_many_arguments,
        reason = "domain seal binds every authority input"
    )]
    pub fn seal(
        state: PredecisionStateRef,
        selected_action: LnsOperatorAction,
        manifest: ExhaustivenessManifest,
        classification: ManifestClassification,
        variables: Vec<PredecisionFactoredVariable>,
        parameters: Vec<PredecisionFactoredParameter>,
        hard_constraints: Vec<PredecisionHardConstraint>,
        disposition: PredecisionDomainDisposition,
        retained_action_count: u64,
    ) -> Result<Self, PredecisionDomainValidationError> {
        let mut domain = Self {
            schema_version: PREDECISION_DOMAIN_SCHEMA_VERSION,
            state,
            selected_action,
            manifest,
            classification,
            variables,
            parameters,
            hard_constraints,
            disposition,
            retained_action_count,
            digest: PredecisionDomainDigest([0; 32]),
        };
        domain.validate_without_digest()?;
        domain.validate_authority_binding()?;
        domain.digest = domain.computed_digest()?;
        Ok(domain)
    }

    /// Validates the existing manifest and factored identities.
    pub fn validate(&self) -> Result<(), PredecisionDomainValidationError> {
        self.validate_without_digest()?;
        self.validate_authority_binding()?;
        if self.digest != self.computed_digest()? {
            return Err(PredecisionDomainValidationError::DigestMismatch);
        }
        Ok(())
    }

    /// Returns the sealed factored-domain digest.
    #[must_use]
    pub const fn digest(&self) -> &PredecisionDomainDigest {
        &self.digest
    }

    /// Validates the selected-action request key as a whole action identity.
    pub fn validate_for_request(
        &self,
        state: &PredecisionStateRef,
        selected_action: &LnsOperatorAction,
        coordinate: &crate::LnsStepDecisionIdentity,
    ) -> Result<(), PredecisionDomainValidationError> {
        self.validate()?;
        if &self.state != state
            || self.state.coordinate() != coordinate
            || self.selected_action != *selected_action
        {
            return Err(PredecisionDomainValidationError::RequestKeyMismatch);
        }
        Ok(())
    }
}
