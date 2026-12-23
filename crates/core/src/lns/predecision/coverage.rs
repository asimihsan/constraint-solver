// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Oracle-owned completion coverage for predecision domains.

#![expect(
    missing_docs,
    reason = "opaque proof internals are documented at the public envelope"
)]

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    CanonicalIdentityDigest, OracleContextDigest, ProjectedDomainClaim,
    ValidatedCompletionCertificate,
};

use super::state::state_digest;
use super::{PredecisionDomainDigest, PredecisionStateRef};

/// Typed projection bytes used to prepare a private domain draft. Digests are
/// computed by the oracle; callers cannot supply post-hoc digest identities.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct PredecisionProjection {
    state: PredecisionStateRef,
    scope: ProofScope,
    member_rows: Vec<Vec<u8>>,
    member_digest: PredecisionDomainDigest,
    mask_digest: PredecisionDomainDigest,
    metadata_digest: PredecisionDomainDigest,
    action_count: u64,
    mode: PredecisionProjectionMode,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "oracle matches this crate-private projection mode"
)]
pub(crate) enum PredecisionProjectionMode {
    ExactRows,
    FactoredProof {
        manifest_identity: CanonicalIdentityDigest,
    },
    ValueProof {
        manifest_identity: CanonicalIdentityDigest,
    },
}

#[expect(
    clippy::multiple_inherent_impl,
    reason = "oracle-only claim projection is separated from draft construction"
)]
impl PredecisionProjection {
    /// Validates typed projection inputs before oracle certification.
    /// Constructs a draft from exact canonical retained rows and separately
    /// derived final-domain metadata digests.
    #[expect(
        clippy::too_many_arguments,
        reason = "exact commitment fields are intentionally explicit"
    )]
    pub(crate) fn from_rows(
        state: PredecisionStateRef,
        scope: ProofScope,
        member_rows: Vec<Vec<u8>>,
        member_digest: PredecisionDomainDigest,
        mask_digest: PredecisionDomainDigest,
        metadata_digest: PredecisionDomainDigest,
        action_count: u64,
    ) -> Result<Self, PredecisionAuthorityValidationError> {
        state
            .validate()
            .map_err(|_error| PredecisionAuthorityValidationError::InvalidState)?;
        if member_rows.is_empty() && action_count != 0 {
            return Err(PredecisionAuthorityValidationError::BindingMismatch);
        }
        Ok(Self {
            state,
            scope,
            member_rows,
            member_digest,
            mask_digest,
            metadata_digest,
            action_count,
            mode: PredecisionProjectionMode::ExactRows,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "factored commitment fields are intentionally explicit"
    )]
    pub(crate) fn factored_proof(
        state: PredecisionStateRef,
        scope: ProofScope,
        manifest_identity: CanonicalIdentityDigest,
        member_digest: PredecisionDomainDigest,
        mask_digest: PredecisionDomainDigest,
        metadata_digest: PredecisionDomainDigest,
        action_count: u64,
    ) -> Result<Self, PredecisionAuthorityValidationError> {
        state
            .validate()
            .map_err(|_error| PredecisionAuthorityValidationError::InvalidState)?;
        Ok(Self {
            state,
            scope,
            member_rows: Vec::new(),
            member_digest,
            mask_digest,
            metadata_digest,
            action_count,
            mode: PredecisionProjectionMode::FactoredProof { manifest_identity },
        })
    }

    pub(crate) fn value_proof(
        state: PredecisionStateRef,
        scope: ProofScope,
        manifest_identity: CanonicalIdentityDigest,
        member_digest: PredecisionDomainDigest,
        mask_digest: PredecisionDomainDigest,
        metadata_digest: PredecisionDomainDigest,
    ) -> Result<Self, PredecisionAuthorityValidationError> {
        state
            .validate()
            .map_err(|_error| PredecisionAuthorityValidationError::InvalidState)?;
        Ok(Self {
            state,
            scope,
            member_rows: Vec::new(),
            member_digest,
            mask_digest,
            metadata_digest,
            action_count: 0,
            mode: PredecisionProjectionMode::ValueProof { manifest_identity },
        })
    }

    pub(crate) fn commitment(
        &self,
        proof_digest: &PredecisionDomainDigest,
    ) -> Result<PredecisionPayloadCommitment, PredecisionAuthorityValidationError> {
        PredecisionPayloadCommitment::new(
            &self.state,
            self.scope.clone(),
            self.member_digest.clone(),
            self.mask_digest.clone(),
            self.metadata_digest.clone(),
            proof_digest.clone(),
            self.action_count,
        )
    }
    pub(crate) const fn mode(&self) -> &PredecisionProjectionMode {
        &self.mode
    }
    pub(crate) const fn state(&self) -> &PredecisionStateRef {
        &self.state
    }
    pub(crate) const fn scope(&self) -> &ProofScope {
        &self.scope
    }
    pub(crate) const fn action_count(&self) -> u64 {
        self.action_count
    }
}

impl PredecisionProjection {
    /// Returns the oracle/checker claim preimage for this exact ordered row
    /// sequence. The canonical encoder is shared with domain enumeration.
    pub(crate) fn projected_domain_claim(&self) -> Option<ProjectedDomainClaim> {
        let ProofScope::Constituent(scope) = &self.scope else {
            return None;
        };
        let rows = self.member_rows.as_slice();
        let digest = crate::domain_enumeration::canonical_projection_digest(rows);
        Some(ProjectedDomainClaim::from_parts(
            scope.clone(),
            self.action_count,
            digest,
        ))
    }
}

/// The part of a manifest covered by a proof.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ProofScope {
    /// The complete validated manifest.
    WholeManifest,
    /// One manifest constituent, identified by operator and dimension.
    Constituent(crate::DomainScope),
}

/// Coverage classification derived from oracle evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PredecisionCoverageClass {
    /// Explicit finite enumeration exhausted every declared occurrence.
    FiniteExhaustive,
    /// Symbolic checker exhausted every legal assignment/projection.
    SymbolicExhaustive,
    /// Symbolic checker established value optimality only.
    SymbolicValueOnly,
    /// Symbolic checker established that no legal assignment exists.
    SymbolicInfeasible,
    /// Deterministic sample coverage.
    Sampled,
    /// Finite and sampled constituents together.
    Hybrid,
    /// Oracle-assembled manifest coverage.
    Aggregate,
}

/// The private two-phase commitment prepared from one validated domain draft.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "oracle consumes this crate-private commitment"
)]
pub(crate) struct PredecisionPayloadCommitment {
    schema_version: u32,
    state_digest: PredecisionDomainDigest,
    scope: ProofScope,
    member_digest: PredecisionDomainDigest,
    mask_digest: PredecisionDomainDigest,
    metadata_digest: PredecisionDomainDigest,
    proof_digest: PredecisionDomainDigest,
    action_count: u64,
}

impl PredecisionPayloadCommitment {
    #[expect(
        clippy::too_many_arguments,
        reason = "commitment fields mirror the sealed payload"
    )]
    pub(crate) fn new(
        state: &PredecisionStateRef,
        scope: ProofScope,
        member_digest: PredecisionDomainDigest,
        mask_digest: PredecisionDomainDigest,
        metadata_digest: PredecisionDomainDigest,
        proof_digest: PredecisionDomainDigest,
        action_count: u64,
    ) -> Result<Self, PredecisionAuthorityValidationError> {
        state
            .validate()
            .map_err(|_error| PredecisionAuthorityValidationError::InvalidState)?;
        Ok(Self {
            schema_version: super::PREDECISION_DOMAIN_SCHEMA_VERSION,
            state_digest: state_digest(state)?,
            scope,
            member_digest,
            mask_digest,
            metadata_digest,
            proof_digest,
            action_count,
        })
    }

    pub(crate) const fn scope(&self) -> &ProofScope {
        &self.scope
    }
    pub(crate) const fn action_count(&self) -> u64 {
        self.action_count
    }
}

/// Oracle-produced proof bound to one exact predecision payload commitment.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CertifiedPredecisionCoverage {
    commitment: PredecisionPayloadCommitment,
    oracle_context: OracleContextDigest,
    certified_projection_digest: PredecisionDomainDigest,
    class: PredecisionCoverageClass,
    certificate: ValidatedCompletionCertificate,
}

impl CertifiedPredecisionCoverage {
    pub(crate) const fn from_oracle(
        commitment: PredecisionPayloadCommitment,
        oracle_context: OracleContextDigest,
        certified_projection_digest: PredecisionDomainDigest,
        class: PredecisionCoverageClass,
        certificate: ValidatedCompletionCertificate,
    ) -> Self {
        Self {
            commitment,
            oracle_context,
            certified_projection_digest,
            class,
            certificate,
        }
    }

    /// Returns the oracle-derived coverage class.
    #[must_use]
    pub const fn class(&self) -> PredecisionCoverageClass {
        self.class
    }
    /// Returns the exact proof scope.
    #[must_use]
    pub const fn scope(&self) -> &ProofScope {
        self.commitment.scope()
    }
    /// Returns the checked action count.
    #[must_use]
    pub const fn action_count(&self) -> u64 {
        self.commitment.action_count()
    }
    /// Returns the certified projection digest.
    #[must_use]
    pub const fn certified_projection_digest(&self) -> &PredecisionDomainDigest {
        &self.certified_projection_digest
    }
    /// Returns the bound oracle context digest.
    #[must_use]
    pub const fn oracle_context_digest(&self) -> &OracleContextDigest {
        &self.oracle_context
    }
    /// Returns the opaque completion certificate.
    #[must_use]
    pub const fn certificate(&self) -> &ValidatedCompletionCertificate {
        &self.certificate
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "validation compares each authority dimension"
    )]
    pub fn validate_for(
        &self,
        state: &PredecisionStateRef,
        scope: &ProofScope,
        member_digest: &PredecisionDomainDigest,
        mask_digest: &PredecisionDomainDigest,
        metadata_digest: &PredecisionDomainDigest,
        proof_digest: &PredecisionDomainDigest,
        action_count: u64,
    ) -> Result<(), PredecisionAuthorityValidationError> {
        let expected_state = state_digest(state)?;
        if self.commitment.schema_version != super::PREDECISION_DOMAIN_SCHEMA_VERSION
            || self.commitment.state_digest != expected_state
            || &self.commitment.scope != scope
            || &self.commitment.member_digest != member_digest
            || &self.commitment.mask_digest != mask_digest
            || &self.commitment.metadata_digest != metadata_digest
            || &self.commitment.proof_digest != proof_digest
            || self.commitment.action_count != action_count
        {
            return Err(PredecisionAuthorityValidationError::BindingMismatch);
        }
        Ok(())
    }
}

/// Typed domain availability and completion disposition.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PredecisionDomainDisposition {
    /// A proof certified by [`crate::CompletionOracle`].
    Certified {
        coverage: Box<CertifiedPredecisionCoverage>,
    },
    /// No members exist for a domain-owned reason.
    Empty { reason: String },
    /// No authoritative provider exists.
    Unsupported {
        reason: super::PredecisionUnsupportedReason,
    },
    /// Capacity omitted members; this is never proof.
    Truncated {
        declared_bound: u64,
        retained_count: u64,
        omitted_count: u64,
    },
}

impl PredecisionDomainDisposition {
    pub(crate) fn validate_count(
        &self,
        actual: u64,
    ) -> Result<(), super::PredecisionDomainValidationError> {
        match self {
            Self::Certified { coverage } if coverage.action_count() != actual => {
                Err(super::PredecisionDomainValidationError::CountMismatch)
            }
            Self::Empty { reason } if actual != 0 || reason.trim().is_empty() => {
                Err(super::PredecisionDomainValidationError::CountMismatch)
            }
            Self::Unsupported { .. } if actual != 0 => {
                Err(super::PredecisionDomainValidationError::CountMismatch)
            }
            Self::Truncated {
                declared_bound,
                retained_count,
                omitted_count,
            } if *retained_count != actual
                || *omitted_count == 0
                || *retained_count > *declared_bound =>
            {
                Err(super::PredecisionDomainValidationError::CountMismatch)
            }
            Self::Certified { .. }
            | Self::Empty { .. }
            | Self::Unsupported { .. }
            | Self::Truncated { .. } => Ok(()),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "coverage binding compares each authority dimension"
    )]
    pub fn validate_coverage(
        &self,
        state: &PredecisionStateRef,
        scope: &ProofScope,
        member: &PredecisionDomainDigest,
        mask: &PredecisionDomainDigest,
        metadata: &PredecisionDomainDigest,
        count: u64,
    ) -> Result<(), super::PredecisionDomainValidationError> {
        if let Self::Certified { coverage } = self {
            coverage
                .validate_for(
                    state,
                    scope,
                    member,
                    mask,
                    metadata,
                    coverage.certified_projection_digest(),
                    count,
                )
                .map_err(super::PredecisionDomainValidationError::Authority)?;
        }
        Ok(())
    }
}

/// Invalid oracle-to-domain binding.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum PredecisionAuthorityValidationError {
    /// The certificate was sealed for a different context.
    #[error("predecision completion certificate context does not match")]
    ContextMismatch,
    /// State reference failed validation.
    #[error("predecision state reference is invalid")]
    InvalidState,
    /// The proof scope or exact projected payload differs.
    #[error("predecision completion coverage binding does not match domain")]
    BindingMismatch,
    /// Canonical serialization failed.
    #[error("failed to serialize predecision authority: {message}")]
    Serialization { message: String },
}

impl From<serde_json::Error> for PredecisionAuthorityValidationError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialization {
            message: error.to_string(),
        }
    }
}
