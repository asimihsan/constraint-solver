// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Backend-neutral bounded proposal-pool contracts.

use super::{
    PREDECISION_DOMAIN_SCHEMA_VERSION, PredecisionCertificationError, PredecisionDomainDigest,
    PredecisionDomainDisposition, PredecisionDomainValidationError, PredecisionStateRef,
    ProofScope,
    certification::{certify_rows, claim_scope},
    count, digest, validate_ordinals,
};
use crate::{
    CompletionOracle, OracleValidationContext, RepairAssignmentFingerprint, RepairCandidateId,
    ValidatedCompletionCertificate,
};
use serde::{Deserialize, Deserializer, Serialize};

/// Pre-choice admission of one retained proposal row.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PredecisionProposalEligibility {
    /// The candidate was admitted to the retained pool.
    Admitted,
    /// The candidate was rejected from the retained pool by pre-choice facts.
    Rejected {
        /// Typed reason known before ranking.
        reason: PredecisionProposalRejectionReason,
    },
}

/// Why a proposal was rejected before ranking.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PredecisionProposalRejectionReason {
    /// The candidate violates a declared hard precondition.
    PreconditionsUnsatisfied,
    /// The candidate is outside the configured admission policy.
    AdmissionPolicy,
    /// The candidate could not be represented by this backend.
    CapabilityUnavailable,
}

/// Typed retained/omitted accounting for a bounded proposal pool.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionProposalAccounting {
    /// Declared capacity/bound for the pool.
    pub declared_bound: u64,
    /// Number of retained candidate rows.
    pub retained_count: u64,
    /// Number omitted because the declared bound was reached.
    pub omitted_count: u64,
}

impl PredecisionProposalAccounting {
    const fn validate(
        self,
        actual: u64,
        disposition: &PredecisionDomainDisposition,
    ) -> Result<(), PredecisionDomainValidationError> {
        if self.retained_count != actual || self.retained_count > self.declared_bound {
            return Err(PredecisionDomainValidationError::CountMismatch);
        }
        match disposition {
            PredecisionDomainDisposition::Truncated {
                declared_bound,
                retained_count,
                omitted_count,
            } if self.declared_bound != *declared_bound
                || self.retained_count != *retained_count
                || self.omitted_count != *omitted_count
                || self.omitted_count == 0
                || self.retained_count != self.declared_bound =>
            {
                Err(PredecisionDomainValidationError::CountMismatch)
            }
            PredecisionDomainDisposition::Truncated { .. } => Ok(()),
            _ if self.omitted_count != 0 => Err(PredecisionDomainValidationError::CountMismatch),
            PredecisionDomainDisposition::Certified { .. }
            | PredecisionDomainDisposition::Empty { .. }
            | PredecisionDomainDisposition::Unsupported { .. } => Ok(()),
        }
    }
}

/// Backend-neutral member of the bounded proposal pool.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionProposalCandidate {
    /// Gap-free order used by the final ranking seam.
    pub canonical_ordinal: u64,
    /// Stable public candidate ID.
    pub candidate_id: RepairCandidateId,
    /// Stable scoped-assignment identity.
    pub assignment_fingerprint: RepairAssignmentFingerprint,
    /// Original backend repair-pool rank retained as provenance. Refinement
    /// outputs may legitimately share this value.
    pub repair_pool_rank: u64,
}

/// Complete bounded proposal pool immediately before ranking.
#[expect(
    clippy::partial_pub_fields,
    reason = "sealed digest remains private while domain payload fields are wire-visible"
)]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PredecisionProposalPool {
    /// Envelope schema.
    pub schema_version: u32,
    /// Exact pre-state.
    pub state: PredecisionStateRef,
    /// Backend-neutral candidates in rank order.
    pub candidates: Vec<PredecisionProposalCandidate>,
    /// Typed pre-choice admission mask aligned with `candidates`.
    pub eligibility_mask: Vec<PredecisionProposalEligibility>,
    /// Declared capacity and omission accounting.
    pub accounting: PredecisionProposalAccounting,
    /// Bound/coverage accounting.
    pub disposition: PredecisionDomainDisposition,
    digest: PredecisionDomainDigest,
}

#[derive(Deserialize)]
struct ProposalPoolWire {
    schema_version: u32,
    state: PredecisionStateRef,
    candidates: Vec<PredecisionProposalCandidate>,
    eligibility_mask: Vec<PredecisionProposalEligibility>,
    accounting: PredecisionProposalAccounting,
    disposition: PredecisionDomainDisposition,
    digest: PredecisionDomainDigest,
}

impl<'de> Deserialize<'de> for PredecisionProposalPool {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ProposalPoolWire::deserialize(deserializer)?;
        let domain = Self::seal_with_bound(
            wire.state,
            wire.accounting.declared_bound,
            wire.candidates,
            wire.eligibility_mask,
            wire.disposition,
        )
        .map_err(serde::de::Error::custom)?;
        if domain.schema_version != wire.schema_version
            || domain.accounting != wire.accounting
            || domain.digest != wire.digest
        {
            return Err(serde::de::Error::custom(
                "predecision proposal-pool wire accounting, digest, or schema mismatch",
            ));
        }
        Ok(domain)
    }
}

impl PredecisionProposalPool {
    /// Certifies and seals a complete bounded proposal pool.
    pub fn certify_and_seal(
        oracle: &CompletionOracle,
        context: &OracleValidationContext,
        certificate: ValidatedCompletionCertificate,
        state: PredecisionStateRef,
        candidates: Vec<PredecisionProposalCandidate>,
    ) -> Result<Self, PredecisionCertificationError> {
        let bound = count(candidates.len())?;
        Self::certify_and_seal_with_bound(
            oracle,
            context,
            certificate,
            state,
            bound,
            candidates,
            vec![PredecisionProposalEligibility::Admitted; usize::try_from(bound).unwrap_or(0)],
        )
    }

    /// Certifies and seals a pool with explicit bound and admission mask.
    #[expect(
        clippy::too_many_arguments,
        reason = "authority inputs are intentionally explicit"
    )]
    pub fn certify_and_seal_with_bound(
        oracle: &CompletionOracle,
        context: &OracleValidationContext,
        certificate: ValidatedCompletionCertificate,
        state: PredecisionStateRef,
        declared_bound: u64,
        candidates: Vec<PredecisionProposalCandidate>,
        eligibility_mask: Vec<PredecisionProposalEligibility>,
    ) -> Result<Self, PredecisionCertificationError> {
        let scope = claim_scope(&certificate)?;
        let accounting = PredecisionProposalAccounting {
            declared_bound,
            retained_count: count(candidates.len())?,
            omitted_count: 0,
        };
        let member_digest =
            Self::member_digest(&state, &candidates, &eligibility_mask, accounting)?;
        let mask_digest = digest(&eligibility_mask)?;
        let metadata_digest = digest(&("predecision-proposal-pool", accounting))?;
        let coverage = certify_rows(
            *oracle,
            context,
            certificate,
            state.clone(),
            scope,
            &candidates,
            member_digest,
            mask_digest,
            metadata_digest,
        )?;
        Ok(Self::seal_with_bound(
            state,
            declared_bound,
            candidates,
            eligibility_mask,
            PredecisionDomainDisposition::Certified {
                coverage: Box::new(coverage),
            },
        )?)
    }

    /// Validates and seals a complete pool, deriving a bound from disposition.
    pub fn seal(
        state: PredecisionStateRef,
        candidates: Vec<PredecisionProposalCandidate>,
        disposition: PredecisionDomainDisposition,
    ) -> Result<Self, PredecisionDomainValidationError> {
        let declared_bound = match &disposition {
            PredecisionDomainDisposition::Truncated { declared_bound, .. } => *declared_bound,
            PredecisionDomainDisposition::Certified { .. }
            | PredecisionDomainDisposition::Empty { .. }
            | PredecisionDomainDisposition::Unsupported { .. } => count(candidates.len())?,
        };
        let eligibility_mask = vec![PredecisionProposalEligibility::Admitted; candidates.len()];
        Self::seal_with_bound(
            state,
            declared_bound,
            candidates,
            eligibility_mask,
            disposition,
        )
    }

    /// Validates and seals a pool with explicit bound and pre-choice mask.
    pub fn seal_with_bound(
        state: PredecisionStateRef,
        declared_bound: u64,
        candidates: Vec<PredecisionProposalCandidate>,
        eligibility_mask: Vec<PredecisionProposalEligibility>,
        disposition: PredecisionDomainDisposition,
    ) -> Result<Self, PredecisionDomainValidationError> {
        let mut pool = Self {
            schema_version: PREDECISION_DOMAIN_SCHEMA_VERSION,
            state,
            candidates,
            eligibility_mask,
            accounting: PredecisionProposalAccounting {
                declared_bound,
                retained_count: 0,
                omitted_count: match &disposition {
                    PredecisionDomainDisposition::Truncated { omitted_count, .. } => *omitted_count,
                    PredecisionDomainDisposition::Certified { .. }
                    | PredecisionDomainDisposition::Empty { .. }
                    | PredecisionDomainDisposition::Unsupported { .. } => 0,
                },
            },
            disposition,
            digest: PredecisionDomainDigest::from_bytes([0; 32]),
        };
        pool.accounting.retained_count = count(pool.candidates.len())?;
        pool.validate_without_digest()?;
        pool.validate_authority_binding()?;
        pool.digest = pool.computed_digest()?;
        Ok(pool)
    }

    /// Validates canonical ranks, identities, mask, bounds, and disposition.
    pub fn validate(&self) -> Result<(), PredecisionDomainValidationError> {
        self.validate_without_digest()?;
        self.validate_authority_binding()?;
        if self.digest != self.computed_digest()? {
            return Err(PredecisionDomainValidationError::DigestMismatch);
        }
        Ok(())
    }

    /// Returns the sealed proposal-pool digest.
    #[must_use]
    pub const fn digest(&self) -> &PredecisionDomainDigest {
        &self.digest
    }

    fn validate_without_digest(&self) -> Result<(), PredecisionDomainValidationError> {
        if self.schema_version != PREDECISION_DOMAIN_SCHEMA_VERSION {
            return Err(PredecisionDomainValidationError::UnsupportedSchema {
                actual: self.schema_version,
            });
        }
        self.state.validate()?;
        validate_ordinals(
            self.candidates
                .iter()
                .map(|candidate| candidate.canonical_ordinal),
        )?;
        if self.eligibility_mask.len() != self.candidates.len() {
            return Err(PredecisionDomainValidationError::CountMismatch);
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut fingerprints = std::collections::BTreeSet::new();
        for candidate in &self.candidates {
            if candidate.candidate_id.as_str().trim().is_empty()
                || candidate.assignment_fingerprint.as_str().trim().is_empty()
                || !ids.insert(candidate.candidate_id.clone())
                || !fingerprints.insert(candidate.assignment_fingerprint.clone())
            {
                return Err(PredecisionDomainValidationError::DuplicateMember);
            }
        }
        self.accounting
            .validate(count(self.candidates.len())?, &self.disposition)?;
        self.disposition
            .validate_count(count(self.candidates.len())?)
    }

    fn member_digest(
        state: &PredecisionStateRef,
        candidates: &[PredecisionProposalCandidate],
        eligibility_mask: &[PredecisionProposalEligibility],
        accounting: PredecisionProposalAccounting,
    ) -> Result<PredecisionDomainDigest, PredecisionDomainValidationError> {
        digest(&(
            PREDECISION_DOMAIN_SCHEMA_VERSION,
            state,
            candidates,
            eligibility_mask,
            accounting,
        ))
    }

    fn computed_digest(&self) -> Result<PredecisionDomainDigest, PredecisionDomainValidationError> {
        digest(&(
            self.schema_version,
            &self.state,
            &self.candidates,
            &self.eligibility_mask,
            &self.accounting,
            &self.disposition,
        ))
    }

    fn validate_authority_binding(&self) -> Result<(), PredecisionDomainValidationError> {
        let member_digest = Self::member_digest(
            &self.state,
            &self.candidates,
            &self.eligibility_mask,
            self.accounting,
        )?;
        let mask_digest = digest(&self.eligibility_mask)?;
        let metadata_digest = digest(&("predecision-proposal-pool", self.accounting))?;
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
            count(self.candidates.len())?,
        )
    }
}
