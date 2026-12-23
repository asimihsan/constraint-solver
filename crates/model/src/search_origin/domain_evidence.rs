// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validated references to caller-owned typed domain evidence.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Source category for LNS evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LnsEvidenceKind {
    /// Evidence came from a synthetic proof fixture.
    SyntheticFixture,
    /// Evidence came from a real runtime integration.
    RealRuntime,
}

/// Bounded evidence-reference policy applied to each operator visit.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsEvidencePolicyConfig {
    /// Evidence source category.
    pub kind: LnsEvidenceKind,
    /// Maximum final violations retained in the ordinary report.
    pub max_final_violations: u64,
    /// Inclusive referenced payload-byte maximum per visit.
    pub max_referenced_payload_bytes_per_visit: u64,
    /// Inclusive referenced-subject maximum per visit.
    pub max_referenced_subjects_per_visit: u64,
}

impl Default for LnsEvidencePolicyConfig {
    fn default() -> Self {
        Self {
            kind: LnsEvidenceKind::SyntheticFixture,
            max_final_violations: 5,
            max_referenced_payload_bytes_per_visit: 64 * 1024,
            max_referenced_subjects_per_visit: 256,
        }
    }
}

/// Schema version for [`DomainEvidenceRef`].
pub const DOMAIN_EVIDENCE_REF_SCHEMA_VERSION: u32 = 1;

/// Hash algorithm used for caller-owned canonical payload bytes.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DomainEvidenceDigestAlgorithm {
    /// SHA-256 over the downstream schema's canonical payload bytes.
    Sha256,
}

/// Text encoding used for the canonical payload digest.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DomainEvidenceDigestEncoding {
    /// Lowercase hexadecimal without a prefix.
    LowerHex,
}

/// Digest declaration for caller-owned canonical payload bytes.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct DomainEvidenceDigest {
    /// Hash algorithm.
    pub algorithm: DomainEvidenceDigestAlgorithm,
    /// Text encoding.
    pub encoding: DomainEvidenceDigestEncoding,
    /// Encoded digest value.
    pub value: String,
}

/// Payload-free reference to caller-owned typed domain evidence.
///
/// The downstream schema owns canonicalization and hashing. The solver only
/// validates identity, digest shape, and declared resource bounds; it never
/// receives or reconstructs the referenced payload bytes.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct DomainEvidenceRef {
    /// Version of this reference envelope.
    pub schema_version: u32,
    /// Stable downstream evidence-kind identity.
    pub evidence_kind: String,
    /// Version of the downstream typed evidence schema.
    pub evidence_schema_version: u32,
    /// Stable downstream subject identity.
    pub subject_id: String,
    /// SHA-256 identity of downstream-owned canonical payload bytes.
    pub payload_digest: DomainEvidenceDigest,
    /// Exact number of canonical payload bytes covered by the digest.
    pub payload_bytes: u64,
    /// Exact number of subjects represented by the payload.
    pub subject_count: u64,
}

impl DomainEvidenceRef {
    /// Validates this reference against the inclusive per-visit evidence policy.
    pub fn validate(
        &self,
        policy: &LnsEvidencePolicyConfig,
    ) -> Result<ValidatedDomainEvidenceRef, DomainEvidenceRefValidationError> {
        self.validate_intrinsic()?;
        validate_policy(self, policy)?;
        Ok(ValidatedDomainEvidenceRef(self.clone()))
    }

    /// Validates the reference shape before applying any visit policy.
    pub fn validate_intrinsic(&self) -> Result<(), DomainEvidenceRefValidationError> {
        validate_intrinsic(self)
    }
}

/// Validated type-state wrapper for a [`DomainEvidenceRef`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedDomainEvidenceRef(DomainEvidenceRef);

impl ValidatedDomainEvidenceRef {
    /// Returns the validated plain-data reference.
    #[must_use]
    pub const fn reference(&self) -> &DomainEvidenceRef {
        &self.0
    }

    /// Consumes the type-state wrapper and returns its plain-data reference.
    #[must_use]
    pub fn into_reference(self) -> DomainEvidenceRef {
        self.0
    }
}

/// Invalid caller-owned domain-evidence reference.
#[derive(Clone, Debug, Eq, Error, PartialEq, serde::Serialize)]
pub enum DomainEvidenceRefValidationError {
    /// Unsupported reference-envelope schema.
    #[error("unsupported domain evidence reference version {actual}; expected {expected}")]
    UnsupportedVersion {
        /// Version implemented by this build.
        expected: u32,
        /// Version supplied by the caller.
        actual: u32,
    },
    /// Evidence-kind identity was empty or whitespace-only.
    #[error("domain evidence kind must not be empty")]
    EmptyEvidenceKind,
    /// Downstream evidence schemas use positive versions.
    #[error("domain evidence schema version must be nonzero")]
    ZeroEvidenceSchemaVersion,
    /// Subject identity was empty or whitespace-only.
    #[error("domain evidence subject ID must not be empty")]
    EmptySubjectId,
    /// SHA-256 lower-hex text was not exactly 64 bytes.
    #[error("domain evidence digest length {actual} is not 64")]
    InvalidDigestLength {
        /// Supplied encoded-byte length.
        actual: u64,
    },
    /// Digest contained uppercase, non-ASCII, or non-hexadecimal text.
    #[error("domain evidence digest must be lowercase hexadecimal")]
    InvalidDigestEncoding,
    /// A present reference must cover at least one payload byte.
    #[error("domain evidence payload-byte declaration must be nonzero")]
    ZeroPayloadBytes,
    /// A present reference must identify at least one subject.
    #[error("domain evidence subject-count declaration must be nonzero")]
    ZeroSubjectCount,
    /// Declared bytes exceeded the inclusive per-visit maximum.
    #[error("domain evidence payload bytes {actual} exceed per-visit maximum {maximum}")]
    PayloadBytesExceeded {
        /// Declared actual bytes.
        actual: u64,
        /// Configured inclusive maximum.
        maximum: u64,
    },
    /// Declared subjects exceeded the inclusive per-visit maximum.
    #[error("domain evidence subject count {actual} exceeds per-visit maximum {maximum}")]
    SubjectCountExceeded {
        /// Declared actual subjects.
        actual: u64,
        /// Configured inclusive maximum.
        maximum: u64,
    },
}

fn validate_intrinsic(
    reference: &DomainEvidenceRef,
) -> Result<(), DomainEvidenceRefValidationError> {
    if reference.schema_version != DOMAIN_EVIDENCE_REF_SCHEMA_VERSION {
        return Err(DomainEvidenceRefValidationError::UnsupportedVersion {
            expected: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
            actual: reference.schema_version,
        });
    }
    if reference.evidence_kind.trim().is_empty() {
        return Err(DomainEvidenceRefValidationError::EmptyEvidenceKind);
    }
    if reference.evidence_schema_version == 0 {
        return Err(DomainEvidenceRefValidationError::ZeroEvidenceSchemaVersion);
    }
    if reference.subject_id.trim().is_empty() {
        return Err(DomainEvidenceRefValidationError::EmptySubjectId);
    }
    let digest_length = reference.payload_digest.value.len();
    if digest_length != 64 {
        let actual = u64::try_from(digest_length).unwrap_or(u64::MAX);
        return Err(DomainEvidenceRefValidationError::InvalidDigestLength { actual });
    }
    if !reference
        .payload_digest
        .value
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(DomainEvidenceRefValidationError::InvalidDigestEncoding);
    }
    if reference.payload_bytes == 0 {
        return Err(DomainEvidenceRefValidationError::ZeroPayloadBytes);
    }
    if reference.subject_count == 0 {
        return Err(DomainEvidenceRefValidationError::ZeroSubjectCount);
    }
    Ok(())
}

const fn validate_policy(
    reference: &DomainEvidenceRef,
    policy: &LnsEvidencePolicyConfig,
) -> Result<(), DomainEvidenceRefValidationError> {
    if reference.payload_bytes > policy.max_referenced_payload_bytes_per_visit {
        return Err(DomainEvidenceRefValidationError::PayloadBytesExceeded {
            actual: reference.payload_bytes,
            maximum: policy.max_referenced_payload_bytes_per_visit,
        });
    }
    if reference.subject_count > policy.max_referenced_subjects_per_visit {
        return Err(DomainEvidenceRefValidationError::SubjectCountExceeded {
            actual: reference.subject_count,
            maximum: policy.max_referenced_subjects_per_visit,
        });
    }
    Ok(())
}
