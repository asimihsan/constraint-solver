// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared typed certification plumbing for caller-owned predecision domains.

use serde::Serialize;

use super::{
    PREDECISION_DOMAIN_SCHEMA_VERSION, PredecisionCertificationError, PredecisionDomainDigest,
    PredecisionDomainDisposition, PredecisionDomainValidationError, PredecisionFactoredDomain,
    PredecisionFactoredParameter, PredecisionFactoredVariable, PredecisionHardConstraint,
    PredecisionStateRef, ProofScope, count, coverage::PredecisionProjection, digest,
    validation::certified_scope_for_action,
};
use crate::{
    CertifiedPredecisionCoverage, CompletionCertificate, CompletionOracle, ExhaustivenessManifest,
    LnsOperatorAction, ManifestClassification, OracleValidationContext,
    ValidatedCompletionCertificate,
};

#[expect(
    clippy::multiple_inherent_impl,
    reason = "certification entrypoint is isolated from domain validation"
)]
impl PredecisionFactoredDomain {
    /// Certifies and seals a factored domain without expanding its product.
    #[expect(clippy::too_many_arguments, reason = "all authority inputs are bound")]
    pub fn certify_and_seal(
        oracle: &CompletionOracle,
        context: &OracleValidationContext,
        certificate: ValidatedCompletionCertificate,
        state: PredecisionStateRef,
        selected_action: LnsOperatorAction,
        manifest: ExhaustivenessManifest,
        classification: ManifestClassification,
        variables: Vec<PredecisionFactoredVariable>,
        parameters: Vec<PredecisionFactoredParameter>,
        hard_constraints: Vec<PredecisionHardConstraint>,
    ) -> Result<Self, PredecisionCertificationError> {
        let retained_action_count = certificate.action_cardinality().unwrap_or(0);
        let member_digest = digest(&(
            PREDECISION_DOMAIN_SCHEMA_VERSION,
            &state,
            &selected_action,
            &manifest,
            &classification,
            &variables,
            &parameters,
            &hard_constraints,
            retained_action_count,
        ))?;
        let mask_digest = digest(&(&variables, &parameters, &hard_constraints))?;
        let manifest_identity = manifest
            .identity_digest()
            .map_err(PredecisionDomainValidationError::from)?;
        let metadata_digest = digest(&manifest_identity)?;
        let value_only = matches!(
            certificate.evidence(),
            CompletionCertificate::SymbolicValueOptimality(_)
        );
        let scope = certified_scope_for_action(&manifest, &selected_action, &certificate)?;
        let projection = if value_only {
            PredecisionProjection::value_proof(
                state.clone(),
                scope,
                manifest_identity,
                member_digest,
                mask_digest,
                metadata_digest,
            )?
        } else {
            PredecisionProjection::factored_proof(
                state.clone(),
                scope,
                manifest_identity,
                member_digest,
                mask_digest,
                metadata_digest,
                retained_action_count,
            )?
        };
        let coverage = certify_projection(*oracle, context, projection, certificate)?;
        Ok(Self::seal(
            state,
            selected_action,
            manifest,
            classification,
            variables,
            parameters,
            hard_constraints,
            PredecisionDomainDisposition::Certified {
                coverage: Box::new(coverage),
            },
            retained_action_count,
        )?)
    }
}

pub(super) fn claim_scope(
    certificate: &ValidatedCompletionCertificate,
) -> Result<crate::DomainScope, PredecisionCertificationError> {
    certificate
        .projected_domain_claim()
        .map(|claim| claim.scope().clone())
        .ok_or({
            PredecisionCertificationError::Authority(
                super::PredecisionAuthorityValidationError::BindingMismatch,
            )
        })
}

#[expect(
    clippy::too_many_arguments,
    reason = "projection fields mirror the authority commitment"
)]
pub(super) fn certify_rows<T: Serialize>(
    oracle: CompletionOracle,
    context: &OracleValidationContext,
    certificate: ValidatedCompletionCertificate,
    state: super::PredecisionStateRef,
    scope: crate::DomainScope,
    rows: &[T],
    member_digest: PredecisionDomainDigest,
    mask_digest: PredecisionDomainDigest,
    metadata_digest: PredecisionDomainDigest,
) -> Result<CertifiedPredecisionCoverage, PredecisionCertificationError> {
    certify_rows_with_scope(
        oracle,
        context,
        certificate,
        state,
        ProofScope::Constituent(scope),
        rows,
        member_digest,
        mask_digest,
        metadata_digest,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "projection fields mirror the authority commitment"
)]
pub(super) fn certify_rows_with_scope<T: Serialize>(
    oracle: CompletionOracle,
    context: &OracleValidationContext,
    certificate: ValidatedCompletionCertificate,
    state: super::PredecisionStateRef,
    scope: ProofScope,
    rows: &[T],
    member_digest: PredecisionDomainDigest,
    mask_digest: PredecisionDomainDigest,
    metadata_digest: PredecisionDomainDigest,
) -> Result<CertifiedPredecisionCoverage, PredecisionCertificationError> {
    let member_rows = rows
        .iter()
        .map(serde_json::to_vec)
        .collect::<Result<Vec<_>, _>>()?;
    let projection = PredecisionProjection::from_rows(
        state,
        scope,
        member_rows,
        member_digest,
        mask_digest,
        metadata_digest,
        count(rows.len())?,
    )?;
    certify_projection(oracle, context, projection, certificate)
}

pub(super) fn certify_projection(
    oracle: CompletionOracle,
    context: &OracleValidationContext,
    projection: PredecisionProjection,
    certificate: ValidatedCompletionCertificate,
) -> Result<CertifiedPredecisionCoverage, PredecisionCertificationError> {
    Ok(oracle.certify_predecision_projection(context, projection, certificate)?)
}
