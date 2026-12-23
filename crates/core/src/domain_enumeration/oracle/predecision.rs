// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use super::{
    CanonicalIdentityDigest, CompletionCertificate, CompletionCertificationError, CompletionOracle,
    ExhaustivenessManifest, OracleContextError, OracleValidationContext,
    ValidatedCompletionCertificate, coverage_class, digest_candidate,
};
use crate::lns::predecision::coverage::{PredecisionProjection, PredecisionProjectionMode};
use crate::{CertifiedPredecisionCoverage, PredecisionDomainDigest, ProofScope};

#[expect(
    clippy::multiple_inherent_impl,
    reason = "predecision context construction is isolated with its certification boundary"
)]
impl OracleValidationContext {
    /// Builds an oracle context whose state identity is derived from the exact
    /// validated predecision state reference.
    pub fn for_predecision(
        manifest: &ExhaustivenessManifest,
        state: &crate::PredecisionStateRef,
        deterministic_context_identity: impl Into<String>,
    ) -> Result<Self, OracleContextError> {
        let state_identity =
            state
                .oracle_state_identity()
                .map_err(|error| OracleContextError::Serialization {
                    message: error.to_string(),
                })?;
        Self::new(manifest, state_identity, deterministic_context_identity)
    }
}

#[expect(
    clippy::multiple_inherent_impl,
    reason = "predecision certification is isolated to keep the oracle module bounded"
)]
impl CompletionOracle {
    /// Certifies a typed predecision projection against the exact validated
    /// oracle context.
    pub(crate) fn certify_predecision_projection(
        self,
        context: &OracleValidationContext,
        projection: PredecisionProjection,
        certificate: ValidatedCompletionCertificate,
    ) -> Result<CertifiedPredecisionCoverage, CompletionCertificationError> {
        let Self = self;
        certificate.validate_context(context)?;
        let state_identity = projection
            .state()
            .oracle_state_identity()
            .map_err(|error| {
                CompletionCertificationError::InvalidContext(OracleContextError::Serialization {
                    message: error.to_string(),
                })
            })?;
        if context.state_identity() != state_identity {
            return Err(CompletionCertificationError::ContextMismatch);
        }

        let evidence_digest = match projection.mode() {
            PredecisionProjectionMode::ExactRows => certify_exact_rows(&projection, &certificate)?,
            PredecisionProjectionMode::FactoredProof { manifest_identity } => {
                certify_factored_projection(context, &projection, &certificate, manifest_identity)?
            }
            PredecisionProjectionMode::ValueProof { manifest_identity } => {
                certify_value_projection(context, &projection, &certificate, manifest_identity)?
            }
        };
        let commitment = projection.commitment(&evidence_digest).map_err(|error| {
            CompletionCertificationError::InvalidContext(OracleContextError::Serialization {
                message: error.to_string(),
            })
        })?;
        let class = coverage_class(certificate.evidence());
        Ok(CertifiedPredecisionCoverage::from_oracle(
            commitment,
            context.digest()?,
            evidence_digest,
            class,
            certificate,
        ))
    }
}

fn certify_exact_rows(
    projection: &PredecisionProjection,
    certificate: &ValidatedCompletionCertificate,
) -> Result<PredecisionDomainDigest, CompletionCertificationError> {
    if certificate.action_cardinality() != Some(projection.action_count()) {
        return Err(CompletionCertificationError::CardinalityMismatch);
    }
    let ProofScope::Constituent(expected_scope) = projection.scope() else {
        return Err(CompletionCertificationError::ConstituentMismatch);
    };
    let Some(draft_claim) = projection.projected_domain_claim() else {
        return Err(CompletionCertificationError::ConstituentMismatch);
    };
    let Some(certificate_claim) = certificate.projected_domain_claim() else {
        return Err(CompletionCertificationError::ConstituentMismatch);
    };
    if draft_claim.scope() != expected_scope
        || certificate.scope() != Some(expected_scope)
        || draft_claim != certificate_claim
    {
        return Err(CompletionCertificationError::ConstituentMismatch);
    }
    Ok(PredecisionDomainDigest::from_bytes(
        *certificate_claim.digest().as_bytes(),
    ))
}

fn certify_factored_projection(
    context: &OracleValidationContext,
    projection: &PredecisionProjection,
    certificate: &ValidatedCompletionCertificate,
    manifest_identity: &CanonicalIdentityDigest,
) -> Result<PredecisionDomainDigest, CompletionCertificationError> {
    if context.manifest_identity() != manifest_identity
        || certificate.action_cardinality() != Some(projection.action_count())
    {
        return Err(CompletionCertificationError::ContextMismatch);
    }
    let digest = match projection.scope() {
        ProofScope::Constituent(expected_scope) => {
            let Some(claim) = certificate.projected_domain_claim() else {
                return Err(CompletionCertificationError::ConstituentMismatch);
            };
            if certificate.scope() != Some(expected_scope) || claim.scope() != expected_scope {
                return Err(CompletionCertificationError::ConstituentMismatch);
            }
            claim.digest().clone()
        }
        ProofScope::WholeManifest => {
            if certificate.scope().is_some() || certificate.projected_domain_claims().is_empty() {
                return Err(CompletionCertificationError::ConstituentMismatch);
            }
            certificate
                .combined_projection_digest()
                .ok_or(CompletionCertificationError::ConstituentMismatch)?
                .clone()
        }
    };
    Ok(PredecisionDomainDigest::from_bytes(*digest.as_bytes()))
}

fn certify_value_projection(
    context: &OracleValidationContext,
    projection: &PredecisionProjection,
    certificate: &ValidatedCompletionCertificate,
    manifest_identity: &CanonicalIdentityDigest,
) -> Result<PredecisionDomainDigest, CompletionCertificationError> {
    let ProofScope::Constituent(expected_scope) = projection.scope() else {
        return Err(CompletionCertificationError::ConstituentMismatch);
    };
    if context.manifest_identity() != manifest_identity
        || certificate.scope() != Some(expected_scope)
        || projection.action_count() != 0
        || !matches!(
            certificate.evidence(),
            CompletionCertificate::SymbolicValueOptimality(_)
        )
    {
        return Err(CompletionCertificationError::WrongEvidenceVariant);
    }
    let digest = digest_candidate(certificate.evidence())?;
    Ok(PredecisionDomainDigest::from_bytes(*digest.as_bytes()))
}
