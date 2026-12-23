// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Manifest-ordered aggregate and hybrid completion certification.

use super::super::certificate::combined_projection_digest;
use super::{
    AggregateConstituentKind, CompletionCertificate, CompletionCertificationError,
    CompletionOracle, OracleValidationContext, ValidatedCompletionCertificate, digest_candidate,
};
use crate::{
    AggregateCompletionCertificate, AggregateConstituentCertificate, HybridCoverageCertificate,
};

#[expect(
    clippy::multiple_inherent_impl,
    reason = "aggregate certification is isolated to keep the oracle module bounded"
)]
impl CompletionOracle {
    /// Assembles one complete certificate from every manifest constituent in
    /// canonical manifest order.
    pub fn certify_aggregate(
        &self,
        context: &OracleValidationContext,
        constituents: Vec<ValidatedCompletionCertificate>,
    ) -> Result<ValidatedCompletionCertificate, CompletionCertificationError> {
        if context.classification.coverage != super::super::manifest::AggregateCoverage::FiniteOnly
        {
            return Err(CompletionCertificationError::WrongEvidenceVariant);
        }
        if constituents.len() != context.expected_constituents.len() {
            return Err(CompletionCertificationError::ConstituentMismatch);
        }
        let mut remaining = constituents;
        let mut assembled = Vec::with_capacity(remaining.len());
        let mut action_count = 0_u64;
        for expected in &context.expected_constituents {
            let matching = remaining
                .iter()
                .position(|certificate| certificate.scope.as_ref() == Some(&expected.scope))
                .ok_or(CompletionCertificationError::ConstituentMismatch)?;
            let certificate = remaining.remove(matching);
            certificate.validate_context(context)?;
            let kind = certificate.constituent_kind()?;
            if !is_exhaustive_constituent(certificate.evidence()) {
                return Err(CompletionCertificationError::WrongEvidenceVariant);
            }
            if kind != expected.kind {
                return Err(CompletionCertificationError::ConstituentMismatch);
            }
            let count = certificate
                .candidate
                .action_cardinality()
                .ok_or(CompletionCertificationError::WrongEvidenceVariant)?;
            action_count = action_count
                .checked_add(count)
                .ok_or(CompletionCertificationError::CardinalityMismatch)?;
            assembled.push(AggregateConstituentCertificate {
                scope: expected.scope.clone(),
                kind,
                action_count: count,
                evidence_digest: digest_candidate(&certificate.candidate)?,
                projection_digest: certificate
                    .projected_domain_claim()
                    .ok_or(CompletionCertificationError::WrongEvidenceVariant)?
                    .digest()
                    .clone(),
            });
        }
        let combined_projection_digest = combined_projection_digest(&assembled);
        Self::seal(
            context,
            None,
            CompletionCertificate::Aggregate(AggregateCompletionCertificate {
                manifest_identity: context.manifest_identity().clone(),
                constituents: assembled,
                action_count,
                combined_projection_digest,
            }),
        )
    }

    /// Assembles exhaustive evidence with one sampled constituent for a hybrid
    /// manifest.
    pub fn certify_hybrid(
        &self,
        context: &OracleValidationContext,
        exhaustive: Vec<ValidatedCompletionCertificate>,
        sampled: ValidatedCompletionCertificate,
    ) -> Result<ValidatedCompletionCertificate, CompletionCertificationError> {
        if context.classification.coverage != super::super::manifest::AggregateCoverage::Hybrid {
            return Err(CompletionCertificationError::WrongEvidenceVariant);
        }
        self.certify_non_exhaustive_coverage(context, exhaustive, vec![sampled])
    }

    /// Assembles manifest-ordered exhaustive and sampled constituent evidence
    /// without strengthening sampled coverage into exhaustive completion.
    #[expect(
        clippy::too_many_lines,
        reason = "coverage assembly keeps all constituent scope checks at one oracle boundary"
    )]
    pub fn certify_non_exhaustive_coverage(
        &self,
        context: &OracleValidationContext,
        exhaustive: Vec<ValidatedCompletionCertificate>,
        sampled: Vec<ValidatedCompletionCertificate>,
    ) -> Result<ValidatedCompletionCertificate, CompletionCertificationError> {
        if !matches!(
            context.classification.coverage,
            super::super::manifest::AggregateCoverage::Hybrid
                | super::super::manifest::AggregateCoverage::Sampled
        ) {
            return Err(CompletionCertificationError::WrongEvidenceVariant);
        }
        let expected_exhaustive = context
            .expected_constituents
            .iter()
            .filter(|expected| expected.kind != AggregateConstituentKind::Sampled)
            .collect::<Vec<_>>();
        let expected_sampled = context
            .expected_constituents
            .iter()
            .filter(|expected| expected.kind == AggregateConstituentKind::Sampled)
            .collect::<Vec<_>>();
        if exhaustive.len() != expected_exhaustive.len()
            || sampled.len() != expected_sampled.len()
            || sampled.is_empty()
        {
            return Err(CompletionCertificationError::ConstituentMismatch);
        }
        let mut finite_digests = Vec::with_capacity(exhaustive.len());
        let mut projection_claims =
            Vec::with_capacity(exhaustive.len().saturating_add(sampled.len()));
        let mut finite_action_count = 0_u64;
        let mut seen_finite = std::collections::BTreeSet::new();
        for (index, certificate) in exhaustive.into_iter().enumerate() {
            certificate.validate_context(context)?;
            let kind = certificate.constituent_kind()?;
            if !matches!(
                kind,
                AggregateConstituentKind::Finite | AggregateConstituentKind::Symbolic
            ) {
                return Err(CompletionCertificationError::WrongEvidenceVariant);
            }
            if !is_exhaustive_constituent(certificate.evidence()) {
                return Err(CompletionCertificationError::WrongEvidenceVariant);
            }
            let scope = certificate
                .scope()
                .ok_or(CompletionCertificationError::ConstituentMismatch)?;
            if expected_exhaustive
                .get(index)
                .map(|expected| &expected.scope)
                != Some(scope)
            {
                return Err(CompletionCertificationError::ConstituentMismatch);
            }
            if !expected_exhaustive
                .iter()
                .any(|expected| expected.scope == *scope)
                || !seen_finite.insert(scope.clone())
            {
                return Err(CompletionCertificationError::ConstituentMismatch);
            }
            finite_action_count = finite_action_count
                .checked_add(
                    certificate
                        .action_cardinality()
                        .ok_or(CompletionCertificationError::CardinalityMismatch)?,
                )
                .ok_or(CompletionCertificationError::CardinalityMismatch)?;
            finite_digests.push(digest_candidate(certificate.evidence())?);
            let claim = certificate
                .projected_domain_claim()
                .ok_or(CompletionCertificationError::WrongEvidenceVariant)?;
            projection_claims.push(AggregateConstituentCertificate {
                scope: scope.clone(),
                kind,
                action_count: claim.count(),
                evidence_digest: digest_candidate(certificate.evidence())?,
                projection_digest: claim.digest().clone(),
            });
        }
        let mut sampled_digests = Vec::with_capacity(sampled.len());
        let mut sampled_action_count = 0_u64;
        let mut seen_sampled = std::collections::BTreeSet::new();
        for (index, certificate) in sampled.into_iter().enumerate() {
            certificate.validate_context(context)?;
            if certificate.constituent_kind()? != AggregateConstituentKind::Sampled {
                return Err(CompletionCertificationError::WrongEvidenceVariant);
            }
            let scope = certificate
                .scope()
                .ok_or(CompletionCertificationError::ConstituentMismatch)?;
            if expected_sampled.get(index).map(|expected| &expected.scope) != Some(scope)
                || !seen_sampled.insert(scope.clone())
            {
                return Err(CompletionCertificationError::ConstituentMismatch);
            }
            let action_count = certificate
                .action_cardinality()
                .ok_or(CompletionCertificationError::CardinalityMismatch)?;
            sampled_action_count = sampled_action_count
                .checked_add(action_count)
                .ok_or(CompletionCertificationError::CardinalityMismatch)?;
            let evidence_digest = digest_candidate(certificate.evidence())?;
            sampled_digests.push(evidence_digest.clone());
            let claim = certificate
                .projected_domain_claim()
                .ok_or(CompletionCertificationError::WrongEvidenceVariant)?;
            projection_claims.push(AggregateConstituentCertificate {
                scope: scope.clone(),
                kind: AggregateConstituentKind::Sampled,
                action_count: claim.count(),
                evidence_digest,
                projection_digest: claim.digest().clone(),
            });
        }
        // Each constituent group is provided in manifest order. Reassemble
        // the groups into full manifest order when their scopes interleave.
        let mut ordered_claims = Vec::with_capacity(projection_claims.len());
        for expected in &context.expected_constituents {
            let position = projection_claims
                .iter()
                .position(|claim| claim.scope == expected.scope)
                .ok_or(CompletionCertificationError::ConstituentMismatch)?;
            ordered_claims.push(projection_claims.remove(position));
        }
        projection_claims = ordered_claims;
        if projection_claims.len() != context.expected_constituents.len()
            || projection_claims
                .iter()
                .zip(&context.expected_constituents)
                .any(|(claim, expected)| {
                    claim.scope != expected.scope || claim.kind != expected.kind
                })
        {
            return Err(CompletionCertificationError::ConstituentMismatch);
        }
        let combined_projection_digest = combined_projection_digest(&projection_claims);
        Self::seal(
            context,
            None,
            CompletionCertificate::Hybrid(HybridCoverageCertificate {
                manifest_identity: context.manifest_identity().clone(),
                finite_certificate_digests: finite_digests,
                sampled_certificate_digests: sampled_digests,
                finite_action_count,
                sampled_action_count,
                projection_claims,
                combined_projection_digest,
            }),
        )
    }
}

const fn is_exhaustive_constituent(certificate: &CompletionCertificate) -> bool {
    matches!(
        certificate,
        CompletionCertificate::CompleteFinite(_)
            | CompletionCertificate::SymbolicInfeasibility(_)
            | CompletionCertificate::SymbolicAllLegalAssignments(_)
    )
}
