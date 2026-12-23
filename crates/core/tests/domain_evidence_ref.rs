// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Domain-evidence reference validation contracts.

use constraint_solver_core::{
    DOMAIN_EVIDENCE_REF_SCHEMA_VERSION, DomainEvidenceDigest, DomainEvidenceDigestAlgorithm,
    DomainEvidenceDigestEncoding, DomainEvidenceRef, DomainEvidenceRefValidationError,
    LnsEvidencePolicyConfig, LnsSearchConfig,
};

fn reference() -> DomainEvidenceRef {
    DomainEvidenceRef {
        schema_version: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
        evidence_kind: "routing-crossings".to_owned(),
        evidence_schema_version: 3,
        subject_id: "edge:e1".to_owned(),
        payload_digest: DomainEvidenceDigest {
            algorithm: DomainEvidenceDigestAlgorithm::Sha256,
            encoding: DomainEvidenceDigestEncoding::LowerHex,
            value: "0123456789abcdef".repeat(4),
        },
        payload_bytes: 64,
        subject_count: 2,
    }
}

fn policy(bytes: u64, subjects: u64) -> LnsEvidencePolicyConfig {
    LnsEvidencePolicyConfig {
        max_referenced_payload_bytes_per_visit: bytes,
        max_referenced_subjects_per_visit: subjects,
        ..LnsEvidencePolicyConfig::default()
    }
}

#[test]
fn validates_at_inclusive_policy_boundaries_without_payload_bytes() {
    let reference = reference();
    let validated = reference
        .validate(&policy(64, 2))
        .expect("inclusive maxima admit exact declarations");

    assert_eq!(validated.reference(), &reference);
    let json = serde_json::to_value(validated.into_reference()).expect("plain-data wire");
    assert_eq!(json["payload_bytes"], serde_json::Value::from(64_u64));
    assert_eq!(json["subject_count"], serde_json::Value::from(2_u64));
    assert!(json.get("payload").is_none());
}

#[test]
fn validated_search_config_is_the_convenience_boundary() {
    let mut config = LnsSearchConfig::synthetic(7, 2);
    config.evidence = policy(64, 2);
    let validated_config = config.validate().expect("config");

    assert_eq!(
        validated_config
            .validate_domain_evidence_ref(&reference())
            .expect("reference")
            .reference(),
        &reference()
    );
}

#[test]
fn rejects_invalid_identity_and_schema_declarations() {
    let cases = [
        (
            {
                let mut value = reference();
                value.schema_version += 1;
                value
            },
            DomainEvidenceRefValidationError::UnsupportedVersion {
                expected: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION,
                actual: DOMAIN_EVIDENCE_REF_SCHEMA_VERSION + 1,
            },
        ),
        (
            {
                let mut value = reference();
                value.evidence_kind = " \t".to_owned();
                value
            },
            DomainEvidenceRefValidationError::EmptyEvidenceKind,
        ),
        (
            {
                let mut value = reference();
                value.evidence_schema_version = 0;
                value
            },
            DomainEvidenceRefValidationError::ZeroEvidenceSchemaVersion,
        ),
        (
            {
                let mut value = reference();
                value.subject_id = " ".to_owned();
                value
            },
            DomainEvidenceRefValidationError::EmptySubjectId,
        ),
    ];

    for (reference, expected) in cases {
        assert_eq!(reference.validate(&policy(64, 2)), Err(expected));
    }
}

#[test]
fn rejects_noncanonical_sha256_text() {
    for (digest, expected) in [
        (
            "a".repeat(63),
            DomainEvidenceRefValidationError::InvalidDigestLength { actual: 63 },
        ),
        (
            "a".repeat(65),
            DomainEvidenceRefValidationError::InvalidDigestLength { actual: 65 },
        ),
        (
            format!("{}A", "a".repeat(63)),
            DomainEvidenceRefValidationError::InvalidDigestEncoding,
        ),
        (
            format!("{}g", "a".repeat(63)),
            DomainEvidenceRefValidationError::InvalidDigestEncoding,
        ),
        (
            format!("{}é", "a".repeat(63)),
            DomainEvidenceRefValidationError::InvalidDigestLength { actual: 65 },
        ),
    ] {
        let mut reference = reference();
        reference.payload_digest.value = digest;
        assert_eq!(reference.validate(&policy(64, 2)), Err(expected));
    }
}

#[test]
fn rejects_zero_and_above_maximum_declarations() {
    let cases = [
        (
            0,
            1,
            policy(64, 2),
            DomainEvidenceRefValidationError::ZeroPayloadBytes,
        ),
        (
            1,
            0,
            policy(64, 2),
            DomainEvidenceRefValidationError::ZeroSubjectCount,
        ),
        (
            65,
            2,
            policy(64, 2),
            DomainEvidenceRefValidationError::PayloadBytesExceeded {
                actual: 65,
                maximum: 64,
            },
        ),
        (
            64,
            3,
            policy(64, 2),
            DomainEvidenceRefValidationError::SubjectCountExceeded {
                actual: 3,
                maximum: 2,
            },
        ),
        (
            1,
            1,
            policy(0, 0),
            DomainEvidenceRefValidationError::PayloadBytesExceeded {
                actual: 1,
                maximum: 0,
            },
        ),
    ];

    for (payload_bytes, subject_count, policy, expected) in cases {
        let mut reference = reference();
        reference.payload_bytes = payload_bytes;
        reference.subject_count = subject_count;
        assert_eq!(reference.validate(&policy), Err(expected));
    }
}

#[test]
fn serde_rejects_unknown_digest_algorithm_and_encoding() {
    let json = serde_json::to_value(reference()).expect("reference wire");
    for (field, unknown) in [("algorithm", "sha512"), ("encoding", "base64")] {
        let mut malformed = json.clone();
        malformed["payload_digest"][field] = serde_json::Value::String(unknown.to_owned());
        let _error = serde_json::from_value::<DomainEvidenceRef>(malformed)
            .expect_err("unknown closed digest metadata");
    }
}
