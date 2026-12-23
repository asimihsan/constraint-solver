// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Opaque completion authority.

use blake3::Hasher;
use serde::{Deserialize, Serialize};

use super::certificate::{
    AggregateConstituentKind, CanonicalProjectionDigest, CertificateDigest,
    CompleteFiniteCertificate, CompletionCertificate, CompletionDisposition, ProjectedDomainClaim,
    SampledCoverageCertificate,
};
use super::enumerator::{DomainScope, FiniteEnumerationOutcome, SampledEnumerationOutcome};
use super::manifest::{
    CanonicalIdentityDigest, DomainClassification, ExhaustivenessManifest, ManifestClassification,
    Stratum,
};
use super::symbolic_proof::CheckedSymbolicCompletion;
use crate::PredecisionCoverageClass;

mod aggregate;
mod error;
mod predecision;
pub use error::{CompletionCertificationError, OracleContextError};

/// Portable state and deterministic execution context bound to a certificate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct OracleValidationContext {
    manifest_identity: CanonicalIdentityDigest,
    proof_checker_identity: String,
    operator_registry: Vec<String>,
    expected_constituents: Vec<ExpectedConstituent>,
    state_identity: String,
    deterministic_context_identity: String,
    classification: ManifestClassification,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
struct ExpectedConstituent {
    scope: DomainScope,
    kind: AggregateConstituentKind,
    cardinality: Option<u64>,
    strata: Vec<Stratum>,
}

impl OracleValidationContext {
    /// Validates the manifest and binds the exact state and deterministic context.
    pub fn new(
        manifest: &ExhaustivenessManifest,
        state_identity_input: impl Into<String>,
        deterministic_context_identity_input: impl Into<String>,
    ) -> Result<Self, OracleContextError> {
        let state_identity = state_identity_input.into();
        let deterministic_context_identity = deterministic_context_identity_input.into();
        if state_identity.trim().is_empty() {
            return Err(OracleContextError::EmptyIdentity {
                field: "state_identity",
            });
        }
        if deterministic_context_identity.trim().is_empty() {
            return Err(OracleContextError::EmptyIdentity {
                field: "deterministic_context_identity",
            });
        }
        manifest.validate()?;
        let manifest_identity = manifest.identity_digest()?;
        let mut expected_constituents = Vec::new();
        for operator in &manifest.operators {
            for dimension in &operator.dimensions {
                let scope = DomainScope::new(
                    operator.operator_id.to_string(),
                    dimension.dimension_id.clone(),
                )
                .map_err(|_error| OracleContextError::InvalidManifestScope)?;
                let (kind, cardinality, strata) = match &dimension.classification {
                    DomainClassification::FiniteEnumerated(finite) => (
                        AggregateConstituentKind::Finite,
                        Some(finite.cardinality),
                        Vec::new(),
                    ),
                    DomainClassification::FiniteSymbolic(_) => {
                        (AggregateConstituentKind::Symbolic, None, Vec::new())
                    }
                    DomainClassification::Unbounded { stratification, .. } => (
                        AggregateConstituentKind::Sampled,
                        None,
                        stratification.strata.clone(),
                    ),
                };
                expected_constituents.push(ExpectedConstituent {
                    scope,
                    kind,
                    cardinality,
                    strata,
                });
            }
        }
        Ok(Self {
            manifest_identity,
            proof_checker_identity: manifest.proof_checker_identity.clone(),
            operator_registry: manifest
                .registry
                .operator_ids
                .iter()
                .map(ToString::to_string)
                .collect(),
            expected_constituents,
            state_identity,
            deterministic_context_identity,
            classification: manifest.validate()?,
        })
    }

    /// Returns the exact enabled operator registry in manifest order.
    #[must_use]
    pub fn operator_registry(&self) -> &[String] {
        &self.operator_registry
    }

    /// Returns the caller-supplied canonical state identity.
    #[must_use]
    pub fn state_identity(&self) -> &str {
        &self.state_identity
    }

    fn expected(
        &self,
        scope: &DomainScope,
        kind: AggregateConstituentKind,
    ) -> Result<&ExpectedConstituent, CompletionCertificationError> {
        self.expected_constituents
            .iter()
            .find(|expected| expected.scope == *scope && expected.kind == kind)
            .ok_or(CompletionCertificationError::ConstituentMismatch)
    }

    /// Returns the validated manifest identity.
    #[must_use]
    pub const fn manifest_identity(&self) -> &CanonicalIdentityDigest {
        &self.manifest_identity
    }

    /// Returns the exact classification derived from the bound manifest.
    #[must_use]
    pub const fn classification(&self) -> &ManifestClassification {
        &self.classification
    }

    /// Returns the proof-checker identity declared by the validated manifest.
    #[must_use]
    pub fn proof_checker_identity(&self) -> &str {
        &self.proof_checker_identity
    }

    pub(super) fn digest(&self) -> Result<OracleContextDigest, OracleContextError> {
        let encoded =
            serde_json::to_vec(self).map_err(|error| OracleContextError::Serialization {
                message: error.to_string(),
            })?;
        let mut hasher = Hasher::new();
        hasher.update(b"constraint-solver/oracle-context/v1");
        hasher.update(&encoded);
        Ok(OracleContextDigest(*hasher.finalize().as_bytes()))
    }
}

/// Stable identity of a validated manifest, state, and deterministic context.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OracleContextDigest([u8; 32]);

impl OracleContextDigest {
    pub(super) const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub(super) const fn invalid() -> Self {
        Self([0; 32])
    }

    pub(super) fn is_invalid(&self) -> bool {
        self.0.iter().all(|byte| *byte == 0)
    }
}

/// Completion authority; raw candidates are not authoritative until certified here.
#[derive(Clone, Copy, Debug, Default)]
pub struct CompletionOracle;

impl CompletionOracle {
    /// Creates a completion authority.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Constructs finite evidence from the actual completed enumeration outcome.
    pub fn certify_finite(
        &self,
        context: &OracleValidationContext,
        outcome: FiniteEnumerationOutcome,
    ) -> Result<ValidatedCompletionCertificate, CompletionCertificationError> {
        let (declared, visited, rejected, retained, aliased) = outcome.counts();
        let expected = context.expected(outcome.scope(), AggregateConstituentKind::Finite)?;
        let Some(expected_cardinality) = expected.cardinality else {
            return Err(CompletionCertificationError::ClassificationMismatch);
        };
        if declared != expected_cardinality {
            return Err(CompletionCertificationError::CardinalityMismatch);
        }
        Self::seal(
            context,
            Some(outcome.scope().clone()),
            CompletionCertificate::CompleteFinite(CompleteFiniteCertificate {
                manifest_identity: context.manifest_identity().clone(),
                declared_cardinality: declared,
                visited_count: visited,
                rejected_count: rejected,
                retained_count: retained,
                aliased_count: aliased,
                occurrence_digest: outcome.occurrence_digest().clone(),
                retained_projection_digest: outcome.retained_projection_digest().clone(),
            }),
        )
    }

    /// Constructs sampled evidence from the actual deterministic sampling outcome.
    pub fn certify_sampled(
        &self,
        context: &OracleValidationContext,
        outcome: SampledEnumerationOutcome,
        eligible_population_identity: impl Into<String>,
        seed_stream_identity: impl Into<String>,
    ) -> Result<ValidatedCompletionCertificate, CompletionCertificationError> {
        let expected = context.expected(outcome.scope(), AggregateConstituentKind::Sampled)?;
        if outcome.strata() != expected.strata {
            return Err(CompletionCertificationError::StrataMismatch);
        }
        let (requested_count, realized_count, rejected_count) = outcome.counts();
        Self::seal(
            context,
            Some(outcome.scope().clone()),
            CompletionCertificate::Sampled(SampledCoverageCertificate {
                manifest_identity: context.manifest_identity().clone(),
                strata: outcome
                    .strata()
                    .iter()
                    .map(|stratum| stratum.identity.clone())
                    .collect(),
                eligible_population_identity: eligible_population_identity.into(),
                requested_count,
                realized_count,
                rejected_count,
                seed_stream_identity: seed_stream_identity.into(),
                sample_digest: outcome.sample_digest().clone(),
                retained_projection_digest: outcome.retained_projection_digest().clone(),
            }),
        )
    }

    /// Seals a symbolic certificate that was constructed by exhaustive checking.
    pub fn certify_checked_symbolic(
        &self,
        context: &OracleValidationContext,
        checked: CheckedSymbolicCompletion,
    ) -> Result<ValidatedCompletionCertificate, CompletionCertificationError> {
        let (context_digest, scope, certificate) = checked.into_parts();
        context.expected(&scope, AggregateConstituentKind::Symbolic)?;
        if context_digest != context.digest()? {
            return Err(CompletionCertificationError::ContextMismatch);
        }
        Self::seal(context, Some(scope), certificate)
    }

    /// Assembles every manifest constituent exactly once in manifest order.
    fn seal(
        context: &OracleValidationContext,
        scope: Option<DomainScope>,
        candidate: CompletionCertificate,
    ) -> Result<ValidatedCompletionCertificate, CompletionCertificationError> {
        candidate.validate(Some(context.manifest_identity()))?;
        Ok(ValidatedCompletionCertificate {
            context_identity: context.digest()?,
            scope,
            candidate,
        })
    }
}

/// Opaque authoritative completion value.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ValidatedCompletionCertificate {
    context_identity: OracleContextDigest,
    scope: Option<DomainScope>,
    candidate: CompletionCertificate,
}

impl ValidatedCompletionCertificate {
    /// Returns the checked completion evidence for read-only projection.
    #[must_use]
    pub const fn evidence(&self) -> &CompletionCertificate {
        &self.candidate
    }

    /// Returns the exact manifest constituent scope, or `None` for an
    /// aggregate certificate.
    #[must_use]
    pub const fn scope(&self) -> Option<&DomainScope> {
        self.scope.as_ref()
    }

    /// Verifies that this opaque certificate was sealed for the exact expected context.
    pub fn validate_context(
        &self,
        expected: &OracleValidationContext,
    ) -> Result<(), CompletionCertificationError> {
        if self.context_identity != expected.digest()? {
            return Err(CompletionCertificationError::ContextMismatch);
        }
        Ok(())
    }

    /// Converts an authoritative certificate into a terminal disposition.
    #[must_use]
    pub fn into_disposition(self) -> Option<CompletionDisposition> {
        matches!(&self.candidate, CompletionCertificate::Aggregate(_))
            .then(|| CompletionDisposition::Complete(Box::new(ValidatedAggregateCompletion(self))))
    }

    pub(crate) const fn constituent_kind(
        &self,
    ) -> Result<AggregateConstituentKind, CompletionCertificationError> {
        match self.candidate {
            CompletionCertificate::CompleteFinite(_) => Ok(AggregateConstituentKind::Finite),
            CompletionCertificate::SymbolicValueOptimality(_)
            | CompletionCertificate::SymbolicInfeasibility(_)
            | CompletionCertificate::SymbolicAllLegalAssignments(_) => {
                Ok(AggregateConstituentKind::Symbolic)
            }
            CompletionCertificate::Sampled(_) => Ok(AggregateConstituentKind::Sampled),
            CompletionCertificate::Hybrid(_) | CompletionCertificate::Aggregate(_) => {
                Err(CompletionCertificationError::WrongEvidenceVariant)
            }
        }
    }

    /// Returns the checked action/projection count when this evidence has one.
    #[must_use]
    pub const fn action_cardinality(&self) -> Option<u64> {
        self.candidate.action_cardinality()
    }

    /// Returns the exact constituent projection claim, when this certificate
    /// denotes one constituent. Value-only and assembled certificates have no
    /// single projected-domain scope.
    #[must_use]
    pub fn projected_domain_claim(&self) -> Option<ProjectedDomainClaim> {
        let scope = self.scope.clone()?;
        let (count, digest): (u64, CanonicalProjectionDigest) = match &self.candidate {
            CompletionCertificate::CompleteFinite(certificate) => (
                certificate.retained_count,
                certificate.retained_projection_digest.clone(),
            ),
            CompletionCertificate::SymbolicAllLegalAssignments(certificate) => (
                certificate.retained_projection_count,
                certificate.retained_projection_digest.clone(),
            ),
            CompletionCertificate::SymbolicInfeasibility(certificate) => {
                (0, certificate.retained_projection_digest.clone())
            }
            CompletionCertificate::Sampled(certificate) => (
                certificate.realized_count,
                certificate.retained_projection_digest.clone(),
            ),
            CompletionCertificate::SymbolicValueOptimality(_)
            | CompletionCertificate::Hybrid(_)
            | CompletionCertificate::Aggregate(_) => return None,
        };
        Some(ProjectedDomainClaim::from_parts(scope, count, digest))
    }

    /// Returns manifest-ordered constituent claims without exposing any
    /// certificate construction surface.  A single-scope certificate yields
    /// one claim; value-only proofs yield none.
    #[must_use]
    pub fn projected_domain_claims(&self) -> Vec<ProjectedDomainClaim> {
        match &self.candidate {
            CompletionCertificate::Hybrid(certificate) => certificate
                .projection_claims
                .iter()
                .map(|claim| {
                    ProjectedDomainClaim::from_parts(
                        claim.scope.clone(),
                        claim.action_count,
                        claim.projection_digest.clone(),
                    )
                })
                .collect(),
            CompletionCertificate::Aggregate(certificate) => certificate
                .constituents
                .iter()
                .map(|claim| {
                    ProjectedDomainClaim::from_parts(
                        claim.scope.clone(),
                        claim.action_count,
                        claim.projection_digest.clone(),
                    )
                })
                .collect(),
            CompletionCertificate::CompleteFinite(_)
            | CompletionCertificate::SymbolicValueOptimality(_)
            | CompletionCertificate::SymbolicInfeasibility(_)
            | CompletionCertificate::SymbolicAllLegalAssignments(_)
            | CompletionCertificate::Sampled(_) => {
                self.projected_domain_claim().into_iter().collect()
            }
        }
    }

    /// Returns the canonical combined digest for an assembled certificate.
    #[must_use]
    pub const fn combined_projection_digest(&self) -> Option<&CanonicalProjectionDigest> {
        match &self.candidate {
            CompletionCertificate::Hybrid(certificate) => {
                Some(&certificate.combined_projection_digest)
            }
            CompletionCertificate::Aggregate(certificate) => {
                Some(&certificate.combined_projection_digest)
            }
            CompletionCertificate::CompleteFinite(_)
            | CompletionCertificate::SymbolicValueOptimality(_)
            | CompletionCertificate::SymbolicInfeasibility(_)
            | CompletionCertificate::SymbolicAllLegalAssignments(_)
            | CompletionCertificate::Sampled(_) => None,
        }
    }
}

/// Aggregate-only completion authority constructible solely by the oracle.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ValidatedAggregateCompletion(ValidatedCompletionCertificate);

impl ValidatedAggregateCompletion {
    /// Returns the aggregate evidence for read-only projection.
    #[must_use]
    pub const fn evidence(&self) -> &CompletionCertificate {
        &self.0.candidate
    }
}

fn digest_candidate(
    candidate: &CompletionCertificate,
) -> Result<CertificateDigest, CompletionCertificationError> {
    let bytes = serde_json::to_vec(candidate).map_err(|error| {
        CompletionCertificationError::InvalidContext(OracleContextError::Serialization {
            message: error.to_string(),
        })
    })?;
    let mut hasher = Hasher::new();
    hasher.update(b"constraint-solver/constituent-evidence/v1");
    hasher.update(&bytes);
    Ok(CertificateDigest::new(*hasher.finalize().as_bytes()))
}

const fn coverage_class(certificate: &CompletionCertificate) -> PredecisionCoverageClass {
    match certificate {
        CompletionCertificate::CompleteFinite(_) => PredecisionCoverageClass::FiniteExhaustive,
        CompletionCertificate::SymbolicAllLegalAssignments(_) => {
            PredecisionCoverageClass::SymbolicExhaustive
        }
        CompletionCertificate::SymbolicValueOptimality(_) => {
            PredecisionCoverageClass::SymbolicValueOnly
        }
        CompletionCertificate::SymbolicInfeasibility(_) => {
            PredecisionCoverageClass::SymbolicInfeasible
        }
        CompletionCertificate::Sampled(_) => PredecisionCoverageClass::Sampled,
        CompletionCertificate::Hybrid(_) => PredecisionCoverageClass::Hybrid,
        CompletionCertificate::Aggregate(_) => PredecisionCoverageClass::Aggregate,
    }
}
