// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Closed completion and failure dispositions for offline enumeration.

use serde::{Deserialize, Serialize};

mod projection;
use super::enumerator::DomainScope;
use super::manifest::CanonicalIdentityDigest;
use super::oracle::ValidatedAggregateCompletion;
pub use projection::{CanonicalProjectionDigest, ProjectedDomainClaim};
pub(super) type ProjectionDigestBuilder = projection::ProjectionDigestBuilder;

pub(super) fn canonical_projection_digest(entries: &[Vec<u8>]) -> CanonicalProjectionDigest {
    projection::canonical_projection_digest(entries)
}

pub(super) fn combined_projection_digest(
    claims: &[AggregateConstituentCertificate],
) -> CanonicalProjectionDigest {
    projection::combined_projection_digest(claims)
}

/// A digest of canonical occurrences, actions, or proof evidence.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct CertificateDigest(pub [u8; 32]);

impl CertificateDigest {
    /// Creates a digest from fixed-width bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Returns the digest bytes without reinterpretation.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub(super) fn is_zero(&self) -> bool {
        self.0.iter().all(|byte| *byte == 0)
    }
}

/// Proof that a finite explicit domain was visited exactly once.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CompleteFiniteCertificate {
    /// Manifest identity covered by this certificate.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Declared finite cardinality.
    pub declared_cardinality: u64,
    /// Canonical members encountered, including rejected members.
    pub visited_count: u64,
    /// Members rejected by typed validation/generation occurrences.
    pub rejected_count: u64,
    /// Canonical retained members.
    pub retained_count: u64,
    /// Convergent aliases of retained members.
    pub aliased_count: u64,
    /// Digest of canonical occurrence order and accounting.
    pub occurrence_digest: CertificateDigest,
    /// Digest of retained projections only; rejected and aliased occurrences
    /// remain represented by `occurrence_digest` and their counters.
    pub retained_projection_digest: CanonicalProjectionDigest,
}

/// Proof of a finite symbolic value-oracle optimum.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicValueCertificate {
    /// Manifest identity covered by this certificate.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Symbolic model identity.
    pub model_identity: String,
    /// Objective identity and tie policy.
    pub objective_identity: String,
    /// Backend identity.
    pub backend_identity: String,
    /// Independent proof-checker identity.
    pub checker_identity: String,
    /// Returned assignment/tie contract identity.
    pub returned_assignment_identity: String,
    /// Digest of checked optimality evidence.
    pub proof_digest: CertificateDigest,
}

/// Proof that a finite symbolic legal domain is empty.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicInfeasibilityCertificate {
    /// Manifest identity covered by this certificate.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Symbolic model identity.
    pub model_identity: String,
    /// Backend identity.
    pub backend_identity: String,
    /// Independent proof-checker identity.
    pub checker_identity: String,
    /// Digest of checked infeasibility evidence.
    pub proof_digest: CertificateDigest,
    /// Canonical empty projection claim.  Infeasibility proof identity is not
    /// reused as a domain projection identity.
    pub retained_projection_digest: CanonicalProjectionDigest,
}

/// Proof that every legal symbolic assignment or projected action was returned.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SymbolicAllLegalAssignmentsCertificate {
    /// Manifest identity covered by this certificate.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Symbolic model identity.
    pub model_identity: String,
    /// Backend identity.
    pub backend_identity: String,
    /// Independent proof-checker identity.
    pub checker_identity: String,
    /// Blocking/projection clause identity.
    pub blocking_policy_identity: String,
    /// Number of full legal CP assignments checked.
    pub full_assignment_count: u64,
    /// First retained occurrence of each semantic projection.
    pub retained_projection_count: u64,
    /// Full legal assignments rejected by semantic projection.
    pub rejected_projection_count: u64,
    /// Later full assignments aliasing an already retained projection.
    pub aliased_projection_count: u64,
    /// Digest of full legal assignments in canonical order.
    pub full_assignment_digest: CertificateDigest,
    /// Digest of retained, rejected, and aliased projection occurrences.
    pub projection_digest: CertificateDigest,
    /// Digest of retained projections only, excluding rejected/aliased
    /// transcript entries represented by `projection_digest`.
    pub retained_projection_digest: CanonicalProjectionDigest,
    /// Final checked exhaustion proof digest.
    pub exhaustion_proof_digest: CertificateDigest,
}

/// Deterministic subset coverage for an unbounded domain.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SampledCoverageCertificate {
    /// Manifest identity covered by this certificate.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Strata and requested counts in canonical order.
    pub strata: Vec<String>,
    /// Eligible population facts, when available.
    pub eligible_population_identity: String,
    /// Requested sample count.
    pub requested_count: u64,
    /// Realized sample count.
    pub realized_count: u64,
    /// Rejected sample occurrences.
    pub rejected_count: u64,
    /// Seed and stream identity.
    pub seed_stream_identity: String,
    /// Digest of realized sampled output.
    pub sample_digest: CertificateDigest,
    /// Digest of exact realized accepted sample entries only.
    pub retained_projection_digest: CanonicalProjectionDigest,
}

/// Non-exhaustive coverage with one or more sampled constituents and optional
/// exhaustive finite or symbolic constituents.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HybridCoverageCertificate {
    /// Manifest identity covered by this certificate.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Complete finite constituent certificate digests.
    pub finite_certificate_digests: Vec<CertificateDigest>,
    /// Sampled constituent certificate digests in manifest order.
    pub sampled_certificate_digests: Vec<CertificateDigest>,
    /// Checked finite constituent action count.
    pub finite_action_count: u64,
    /// Checked sampled constituent action count.
    pub sampled_action_count: u64,
    /// Manifest-ordered constituent projection claims.
    pub projection_claims: Vec<AggregateConstituentCertificate>,
    /// Canonical digest of the ordered constituent claims.
    pub combined_projection_digest: CanonicalProjectionDigest,
}

/// Manifest-derived constituent kind in a fully assembled aggregate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AggregateConstituentKind {
    /// Explicit finite enumeration.
    Finite,
    /// Symbolic value or exhaustion proof.
    Symbolic,
    /// Deterministic sampled subset.
    Sampled,
}

/// One exactly keyed constituent of an aggregate certificate.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AggregateConstituentCertificate {
    /// Exact operator/dimension identity.
    pub scope: DomainScope,
    /// Manifest-derived constituent kind.
    pub kind: AggregateConstituentKind,
    /// Checked action count contributed to the tree.
    pub action_count: u64,
    /// Canonical constituent evidence digest.
    pub evidence_digest: CertificateDigest,
    /// Canonical digest of this constituent's retained projection sequence.
    pub projection_digest: CanonicalProjectionDigest,
}

/// Fully assembled authority for every manifest constituent.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AggregateCompletionCertificate {
    /// Manifest identity covered by this aggregate.
    pub manifest_identity: CanonicalIdentityDigest,
    /// Every operator/dimension exactly once in manifest order.
    pub constituents: Vec<AggregateConstituentCertificate>,
    /// Checked total action count.
    pub action_count: u64,
    /// Canonical digest of manifest-ordered constituent projection claims.
    pub combined_projection_digest: CanonicalProjectionDigest,
}

/// Unvalidated completion evidence candidate.
///
/// Callers must pass this through
/// [`CompletionOracle`](super::oracle::CompletionOracle) before it can enter a
/// [`CompletionDisposition::Complete`] variant.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CompletionCertificate {
    /// Complete explicit finite enumeration.
    CompleteFinite(CompleteFiniteCertificate),
    /// Finite symbolic value-oracle optimality.
    SymbolicValueOptimality(SymbolicValueCertificate),
    /// Finite symbolic value-oracle infeasibility.
    SymbolicInfeasibility(SymbolicInfeasibilityCertificate),
    /// Exhaustive symbolic solution-set/action projection.
    SymbolicAllLegalAssignments(SymbolicAllLegalAssignmentsCertificate),
    /// Deterministic unbounded subset.
    Sampled(SampledCoverageCertificate),
    /// Mixed finite and sampled constituents.
    Hybrid(HybridCoverageCertificate),
    /// Fully assembled manifest authority; only this variant can complete/tree-expand.
    Aggregate(AggregateCompletionCertificate),
}

/// Non-completion pause produced by interruption or a deterministic boundary.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PausedCheckpoint {
    /// Checkpoint identity.
    pub checkpoint_identity: String,
    /// Exact next canonical work item or proof step.
    pub next_work_identity: String,
}

/// Typed oracle failure retained for diagnosis, never as a terminal outcome.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OracleFailure {
    /// Stable failure kind.
    pub kind: OracleFailureKind,
    /// Human-readable diagnostic context.
    pub message: String,
}

/// Closed oracle failure kinds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum OracleFailureKind {
    /// Backend or checker cannot provide the required proof.
    UnsupportedProofCapability,
    /// Arithmetic exceeded a fixed-width bound.
    ArithmeticOverflow,
    /// Backend output could not be decoded or validated.
    MalformedOutput,
    /// State could not be restored or cloned.
    InvalidStateRestoration,
    /// Generator or branch application failed.
    ExecutionFailure,
    /// Evidence failed independent checking.
    UnverifiableEvidence,
}

/// A result disposition that keeps pause/failure outside valid certificates.
///
/// A constituent certificate cannot be substituted for aggregate authority:
///
/// ```compile_fail
/// use constraint_solver_core::{
///     CompletionDisposition, ValidatedCompletionCertificate,
/// };
///
/// fn bypass(constituent: ValidatedCompletionCertificate) {
///     let _ = CompletionDisposition::Complete(Box::new(constituent));
/// }
/// ```
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub enum CompletionDisposition {
    /// Opaque context-bound aggregate certificate.
    Complete(Box<ValidatedAggregateCompletion>),
    /// Resume later from an exact checkpoint.
    Paused(PausedCheckpoint),
    /// Failed oracle work.
    Failed(OracleFailure),
}

impl CompletionCertificate {
    /// Returns whether this candidate needs an independent symbolic proof checker.
    #[must_use]
    pub const fn requires_proof_check(&self) -> bool {
        matches!(
            self,
            Self::SymbolicValueOptimality(_)
                | Self::SymbolicInfeasibility(_)
                | Self::SymbolicAllLegalAssignments(_)
        )
    }

    pub(super) const fn action_cardinality(&self) -> Option<u64> {
        match self {
            Self::CompleteFinite(certificate) => Some(certificate.retained_count),
            Self::SymbolicAllLegalAssignments(certificate) => {
                Some(certificate.retained_projection_count)
            }
            Self::SymbolicInfeasibility(_) => Some(0),
            Self::Sampled(certificate) => Some(certificate.realized_count),
            Self::Aggregate(certificate) => Some(certificate.action_count),
            Self::Hybrid(certificate) => certificate
                .finite_action_count
                .checked_add(certificate.sampled_action_count),
            Self::SymbolicValueOptimality(_) => None,
        }
    }
}

mod validation;
pub use validation::CertificateValidationError;
