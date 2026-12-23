// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{
    AggregateConstituentKind, CanonicalIdentityDigest, CanonicalProjectionDigest,
    CertificateDigest, CompletionCertificate, combined_projection_digest,
};
use thiserror::Error;

/// Certificate validation failures.
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum CertificateValidationError {
    /// A required identity is empty.
    #[error("certificate identity `{field}` is empty")]
    EmptyIdentity {
        /// Identity field name.
        field: &'static str,
    },
    /// Arithmetic accounting does not match the declared cardinality.
    #[error("certificate count accounting disagrees with its declared total")]
    CountMismatch,
    /// A required digest is all zeroes.
    #[error("certificate digest `{field}` is invalid")]
    InvalidDigest {
        /// Digest field name.
        field: &'static str,
    },
    /// A symbolic certificate declares no legal assignments.
    #[error("symbolic exhaustive certificate has no legal assignments")]
    EmptySolutionSet,
    /// The certificate references another manifest.
    #[error("certificate manifest identity does not match the expected manifest")]
    ManifestMismatch,
    /// A sampled certificate has inconsistent counts.
    #[error("sampled certificate realized count exceeds requested count")]
    SampleCountMismatch,
}

#[expect(
    clippy::multiple_inherent_impl,
    reason = "large closed-certificate validation is isolated from its accessors"
)]
impl CompletionCertificate {
    /// Validates internal evidence and, when supplied, the expected manifest identity.
    #[expect(
        clippy::too_many_lines,
        reason = "one closed validation boundary keeps certificate variants fail-closed"
    )]
    pub fn validate(
        &self,
        expected_manifest: Option<&CanonicalIdentityDigest>,
    ) -> Result<(), CertificateValidationError> {
        let manifest = match self {
            Self::CompleteFinite(certificate) => {
                let retained = certificate
                    .retained_count
                    .checked_add(certificate.aliased_count)
                    .and_then(|count| count.checked_add(certificate.rejected_count));
                if certificate.visited_count != certificate.declared_cardinality
                    || retained != Some(certificate.visited_count)
                {
                    return Err(CertificateValidationError::CountMismatch);
                }
                validate_digest(&certificate.occurrence_digest, "occurrence_digest")?;
                validate_projection_digest(
                    &certificate.retained_projection_digest,
                    "retained_projection_digest",
                )?;
                &certificate.manifest_identity
            }
            Self::SymbolicValueOptimality(certificate) => {
                validate_symbolic_identity(certificate.model_identity.as_str(), "model_identity")?;
                validate_symbolic_identity(
                    certificate.objective_identity.as_str(),
                    "objective_identity",
                )?;
                validate_symbolic_identity(
                    certificate.backend_identity.as_str(),
                    "backend_identity",
                )?;
                validate_symbolic_identity(
                    certificate.checker_identity.as_str(),
                    "checker_identity",
                )?;
                validate_symbolic_identity(
                    certificate.returned_assignment_identity.as_str(),
                    "returned_assignment_identity",
                )?;
                validate_digest(&certificate.proof_digest, "proof_digest")?;
                &certificate.manifest_identity
            }
            Self::SymbolicInfeasibility(certificate) => {
                validate_symbolic_identity(certificate.model_identity.as_str(), "model_identity")?;
                validate_symbolic_identity(
                    certificate.backend_identity.as_str(),
                    "backend_identity",
                )?;
                validate_symbolic_identity(
                    certificate.checker_identity.as_str(),
                    "checker_identity",
                )?;
                validate_digest(&certificate.proof_digest, "proof_digest")?;
                validate_projection_digest(
                    &certificate.retained_projection_digest,
                    "retained_projection_digest",
                )?;
                &certificate.manifest_identity
            }
            Self::SymbolicAllLegalAssignments(certificate) => {
                validate_symbolic_identity(certificate.model_identity.as_str(), "model_identity")?;
                validate_symbolic_identity(
                    certificate.backend_identity.as_str(),
                    "backend_identity",
                )?;
                validate_symbolic_identity(
                    certificate.checker_identity.as_str(),
                    "checker_identity",
                )?;
                validate_symbolic_identity(
                    certificate.blocking_policy_identity.as_str(),
                    "blocking_policy_identity",
                )?;
                let accounted = certificate
                    .retained_projection_count
                    .checked_add(certificate.rejected_projection_count)
                    .and_then(|count| count.checked_add(certificate.aliased_projection_count));
                if certificate.full_assignment_count == 0 {
                    return Err(CertificateValidationError::EmptySolutionSet);
                }
                if accounted != Some(certificate.full_assignment_count) {
                    return Err(CertificateValidationError::CountMismatch);
                }
                validate_digest(
                    &certificate.full_assignment_digest,
                    "full_assignment_digest",
                )?;
                validate_digest(&certificate.projection_digest, "projection_digest")?;
                validate_projection_digest(
                    &certificate.retained_projection_digest,
                    "retained_projection_digest",
                )?;
                validate_digest(
                    &certificate.exhaustion_proof_digest,
                    "exhaustion_proof_digest",
                )?;
                &certificate.manifest_identity
            }
            Self::Sampled(certificate) => {
                if certificate.realized_count > certificate.requested_count {
                    return Err(CertificateValidationError::SampleCountMismatch);
                }
                validate_symbolic_identity(
                    certificate.eligible_population_identity.as_str(),
                    "eligible_population_identity",
                )?;
                validate_symbolic_identity(
                    certificate.seed_stream_identity.as_str(),
                    "seed_stream_identity",
                )?;
                validate_digest(&certificate.sample_digest, "sample_digest")?;
                validate_projection_digest(
                    &certificate.retained_projection_digest,
                    "retained_projection_digest",
                )?;
                &certificate.manifest_identity
            }
            Self::Hybrid(certificate) => {
                if certificate.sampled_certificate_digests.is_empty() {
                    return Err(CertificateValidationError::EmptySolutionSet);
                }
                for digest in &certificate.finite_certificate_digests {
                    validate_digest(digest, "finite_certificate_digest")?;
                }
                for digest in &certificate.sampled_certificate_digests {
                    validate_digest(digest, "sampled_certificate_digest")?;
                }
                certificate
                    .finite_action_count
                    .checked_add(certificate.sampled_action_count)
                    .ok_or(CertificateValidationError::CountMismatch)?;
                if certificate.projection_claims.is_empty()
                    || certificate.projection_claims.len()
                        != certificate.finite_certificate_digests.len()
                            + certificate.sampled_certificate_digests.len()
                    || certificate
                        .projection_claims
                        .iter()
                        .any(|claim| claim.projection_digest.is_zero())
                    || certificate
                        .projection_claims
                        .iter()
                        .enumerate()
                        .any(|(index, claim)| {
                            certificate.projection_claims[..index]
                                .iter()
                                .any(|prior| prior.scope == claim.scope)
                        })
                    || certificate
                        .projection_claims
                        .iter()
                        .filter(|claim| claim.kind == AggregateConstituentKind::Sampled)
                        .count()
                        != certificate.sampled_certificate_digests.len()
                    || certificate
                        .projection_claims
                        .iter()
                        .try_fold(0_u64, |sum, claim| sum.checked_add(claim.action_count))
                        != certificate
                            .finite_action_count
                            .checked_add(certificate.sampled_action_count)
                    || combined_projection_digest(&certificate.projection_claims)
                        != certificate.combined_projection_digest
                {
                    return Err(CertificateValidationError::CountMismatch);
                }
                validate_projection_digest(
                    &certificate.combined_projection_digest,
                    "combined_projection_digest",
                )?;
                &certificate.manifest_identity
            }
            Self::Aggregate(certificate) => {
                if certificate.constituents.is_empty()
                    || certificate
                        .constituents
                        .iter()
                        .any(|item| item.evidence_digest.is_zero())
                    || certificate
                        .constituents
                        .iter()
                        .try_fold(0_u64, |sum, item| sum.checked_add(item.action_count))
                        != Some(certificate.action_count)
                    || certificate
                        .constituents
                        .iter()
                        .any(|item| item.projection_digest.is_zero())
                    || certificate
                        .constituents
                        .iter()
                        .enumerate()
                        .any(|(index, item)| {
                            certificate.constituents[..index]
                                .iter()
                                .any(|prior| prior.scope == item.scope)
                        })
                    || combined_projection_digest(&certificate.constituents)
                        != certificate.combined_projection_digest
                {
                    return Err(CertificateValidationError::CountMismatch);
                }
                &certificate.manifest_identity
            }
        };
        if expected_manifest.is_some_and(|expected| expected != manifest) {
            return Err(CertificateValidationError::ManifestMismatch);
        }
        Ok(())
    }
}

fn validate_symbolic_identity(
    value: &str,
    field: &'static str,
) -> Result<(), CertificateValidationError> {
    if value.trim().is_empty() {
        Err(CertificateValidationError::EmptyIdentity { field })
    } else {
        Ok(())
    }
}

fn validate_digest(
    digest: &CertificateDigest,
    field: &'static str,
) -> Result<(), CertificateValidationError> {
    if digest.is_zero() {
        Err(CertificateValidationError::InvalidDigest { field })
    } else {
        Ok(())
    }
}

fn validate_projection_digest(
    digest: &CanonicalProjectionDigest,
    field: &'static str,
) -> Result<(), CertificateValidationError> {
    if digest.is_zero() {
        Err(CertificateValidationError::InvalidDigest { field })
    } else {
        Ok(())
    }
}
