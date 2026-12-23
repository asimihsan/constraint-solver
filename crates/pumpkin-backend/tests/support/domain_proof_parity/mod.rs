// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! One real-API semantic fixture executed unchanged natively and in browsers.

#![allow(
    clippy::definition_in_module_root,
    reason = "shared integration-test fixture roots expose one reusable helper API"
)]
#![allow(
    clippy::integer_division,
    clippy::integer_division_remainder_used,
    clippy::missing_assert_message,
    clippy::panic,
    clippy::redundant_pub_crate,
    clippy::trivially_copy_pass_by_ref,
    clippy::unnecessary_wraps,
    reason = "shared executable test fixture uses fail-fast assertions and callback signatures"
)]

mod certificates;
pub(crate) mod manifest;
mod symbolic;
pub(crate) mod tree;

use constraint_solver_core::{
    BoundaryFace, CheckpointAuthority, DomainScope, EnumerationRunIdentity, FacePortCounts,
    FiniteOccurrenceDecision, FiniteRunDisposition, SamplingStratum, ShardMerger, ShardOutput,
    ShardRange, TreeExpansionError, TreeReplayCheckpoint, TreeRunDisposition,
    canonical_port_position, canonical_port_positions, canonical_port_positions_all_faces,
    canonical_port_positions_by_face, enumerate_finite, enumerate_stratified, resume_finite,
    run_finite_until,
};
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use std::fmt::Write as _;

const PINNED_CHECKPOINT: &[u8] = include_bytes!("../../fixtures/domain_proof_checkpoint.json");

#[derive(Serialize)]
struct DomainParityReport {
    schema: &'static str,
    ports: PortProjection,
    finite: serde_json::Value,
    sampled: serde_json::Value,
    sampled_certificate: serde_json::Value,
    mixed_aggregate_certificate: serde_json::Value,
    certificate_negative_dispositions: Vec<NegativeDisposition>,
    finite_resumed: serde_json::Value,
    finite_shard_digest: Vec<u8>,
    symbolic_certificate: serde_json::Value,
    tree: serde_json::Value,
    negative_dispositions: Vec<NegativeDisposition>,
}

#[derive(Serialize)]
struct PortProjection {
    independent: serde_json::Value,
    larger_all_faces: serde_json::Value,
    ordinal_error: String,
    overflow_error: String,
}

#[derive(Serialize)]
struct NegativeDisposition {
    scenario: &'static str,
    disposition: &'static str,
}

pub(crate) fn canonical_report_bytes() -> Vec<u8> {
    let finite = finite_outcome();
    let finite_bytes = serde_json::to_value(&finite).expect("finite JSON");
    let sampled = enumerate_stratified(
        DomainScope::new("sample", "temperature").expect("sample scope"),
        vec![
            SamplingStratum {
                identity: "cold".to_owned(),
                requested_count: 1,
            },
            SamplingStratum {
                identity: "hot".to_owned(),
                requested_count: 2,
            },
        ],
        [
            ("hot".to_owned(), 30_u8),
            ("cold".to_owned(), 10),
            ("hot".to_owned(), 20),
            ("unknown".to_owned(), 99),
        ],
        |value| vec![*value],
    )
    .expect("sampled fixture");
    let sampled_bytes = serde_json::to_value(&sampled).expect("sampled JSON");
    let mut mixed = certificates::mixed_certificates();
    let resumed = finite_resumed();
    assert_eq!(resumed, finite);
    let shard_digest = finite_shard_digest();
    assert_eq!(shard_digest, finite.occurrence_digest().as_bytes().to_vec());
    let symbolic_bytes = symbolic::checked_symbolic_bytes();
    let tree_bytes = tree::canonical_tree_bytes();
    let report = DomainParityReport {
        schema: "constraint-solver/domain-proof-parity/v2",
        ports: port_projection(),
        finite: finite_bytes,
        sampled: sampled_bytes,
        sampled_certificate: serde_json::to_value(mixed.sampled().evidence())
            .expect("sampled certificate JSON"),
        mixed_aggregate_certificate: serde_json::to_value(mixed.aggregate().evidence())
            .expect("mixed aggregate JSON"),
        certificate_negative_dispositions: mixed.negative_dispositions(),
        finite_resumed: serde_json::to_value(resumed).expect("resumed finite JSON"),
        finite_shard_digest: shard_digest,
        symbolic_certificate: serde_json::from_slice(&symbolic_bytes).expect("symbolic JSON"),
        tree: serde_json::from_slice(&tree_bytes).expect("tree JSON"),
        negative_dispositions: negative_dispositions(),
    };
    serde_json::to_vec(&report).expect("canonical parity report")
}

pub(crate) fn checkpoint_sha256_hex() -> String {
    sha256_hex(PINNED_CHECKPOINT)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut encoded, byte| {
            write!(&mut encoded, "{byte:02x}").expect("writing to String is infallible");
            encoded
        })
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn assert_component_digests(actual_bytes: &[u8], expected_bytes: &[u8]) {
    let actual_json: serde_json::Value =
        serde_json::from_slice(actual_bytes).expect("actual report JSON");
    let expected_json: serde_json::Value =
        serde_json::from_slice(expected_bytes).expect("expected report JSON");
    let actual_object = actual_json.as_object().expect("actual report object");
    let expected_object = expected_json.as_object().expect("expected report object");
    for (key, actual_value) in actual_object {
        let expected_value = expected_object.get(key).expect("expected report key");
        assert_json_parity(key, actual_value, expected_value);
    }
}

#[cfg(target_arch = "wasm32")]
fn assert_json_parity(path: &str, actual: &serde_json::Value, expected: &serde_json::Value) {
    match (actual, expected) {
        (serde_json::Value::Object(actual_object), serde_json::Value::Object(expected_object)) => {
            assert_eq!(
                actual_object.len(),
                expected_object.len(),
                "object-size={path}"
            );
            for (key, actual_value) in actual_object {
                let expected_value = expected_object.get(key).expect("expected object key");
                assert_json_parity(&format!("{path}.{key}"), actual_value, expected_value);
            }
        }
        (serde_json::Value::Array(actual_values), serde_json::Value::Array(expected_values)) => {
            assert_eq!(
                actual_values.len(),
                expected_values.len(),
                "array-size={path}"
            );
            for (index, (actual_value, expected_value)) in
                actual_values.iter().zip(expected_values.iter()).enumerate()
            {
                assert_json_parity(&format!("{path}[{index}]"), actual_value, expected_value);
            }
        }
        _ => assert_eq!(actual, expected, "value={path}"),
    }
}

pub(crate) const fn pinned_checkpoint_bytes() -> &'static [u8] {
    PINNED_CHECKPOINT
}

pub(crate) fn assert_pinned_checkpoint_resumes() {
    assert_eq!(tree::native_checkpoint_bytes(), PINNED_CHECKPOINT);
    let expected = tree::canonical_tree_bytes();
    assert_eq!(tree::resume_pinned_checkpoint(PINNED_CHECKPOINT), expected);
}

fn port_projection() -> PortProjection {
    let independent = canonical_port_positions_by_face(FacePortCounts::new(0, 1, 2, 3))
        .expect("independent face counts");
    assert_eq!(
        independent.iter().map(|port| port.face).collect::<Vec<_>>(),
        vec![
            BoundaryFace::South,
            BoundaryFace::East,
            BoundaryFace::East,
            BoundaryFace::West,
            BoundaryFace::West,
            BoundaryFace::West,
        ]
    );
    let larger = canonical_port_positions_all_faces(7).expect("larger all-face count");
    for face in [
        BoundaryFace::North,
        BoundaryFace::South,
        BoundaryFace::East,
        BoundaryFace::West,
    ] {
        let ports = canonical_port_positions(face, 7).expect("face positions");
        assert_eq!(ports.len(), 7);
        assert_eq!(ports[0].ordinal, 1);
        assert_eq!(
            (ports[0].value.numerator, ports[0].value.denominator),
            (1, 8)
        );
        assert_eq!(ports[3].ordinal, 4);
        assert_eq!(
            (ports[3].value.numerator, ports[3].value.denominator),
            (1, 2)
        );
        assert_eq!(ports[6].ordinal, 7);
    }
    PortProjection {
        independent: serde_json::to_value(independent).expect("independent ports JSON"),
        larger_all_faces: serde_json::to_value(larger).expect("larger ports JSON"),
        ordinal_error: canonical_port_position(BoundaryFace::North, 3, 4)
            .expect_err("ordinal overflow")
            .to_string(),
        overflow_error: canonical_port_positions(BoundaryFace::West, u32::MAX)
            .expect_err("port count overflow")
            .to_string(),
    }
}

const fn members() -> [u8; 5] {
    [0, 1, 2, 2, 4]
}

fn decision(
    value: &u8,
) -> Result<FiniteOccurrenceDecision, constraint_solver_core::FiniteEnumerationFailure> {
    if *value == 4 {
        Ok(FiniteOccurrenceDecision::Rejected {
            code: "reserved".to_owned(),
            evidence: vec![4],
        })
    } else {
        Ok(FiniteOccurrenceDecision::Candidate {
            fingerprint: vec![*value],
        })
    }
}

fn finite_outcome() -> constraint_solver_core::FiniteEnumerationOutcome {
    enumerate_finite(
        DomainScope::new("move", "grid-segment").expect("finite scope"),
        5,
        members(),
        decision,
    )
    .expect("finite fixture")
}

fn finite_run() -> EnumerationRunIdentity {
    let manifest = manifest::tree_manifest(
        "domain-parity/finite-schema/v1",
        "domain-parity/finite-revision/v1",
        "domain-parity/finite-capability/v1",
    );
    let context = constraint_solver_core::OracleValidationContext::new(
        &manifest,
        "domain-parity/finite-state/v1",
        "seed:126/stream:finite/cursor:0",
    )
    .expect("finite context");
    EnumerationRunIdentity::new(
        &context,
        DomainScope::new("move", "grid-segment").expect("finite scope"),
        "domain-parity/finite-source/v1",
        &members(),
        |value| vec![*value],
    )
    .expect("finite run")
}

fn finite_resumed() -> constraint_solver_core::FiniteEnumerationOutcome {
    let run = finite_run();
    let authority =
        CheckpointAuthority::new("domain-parity/finite-key/v1", [33; 32]).expect("authority");
    let FiniteRunDisposition::Paused(checkpoint) = run_finite_until(
        &run,
        &authority,
        &members(),
        2,
        |value| vec![*value],
        decision,
    )
    .expect("bounded finite run") else {
        panic!("bounded finite run must pause");
    };
    let encoded = checkpoint.encode().expect("finite checkpoint");
    let decoded = constraint_solver_core::FiniteEnumerationCheckpoint::decode(&encoded, &authority)
        .expect("finite checkpoint decode");
    resume_finite(
        &run,
        &authority,
        &members(),
        &decoded,
        |value| vec![*value],
        decision,
    )
    .expect("finite resume")
}

fn finite_shard_digest() -> Vec<u8> {
    let run = finite_run();
    let ranges = [
        ShardRange::new(0, 2).expect("first range"),
        ShardRange::new(2, 5).expect("second range"),
    ];
    let values = members();
    let outputs = ranges.map(|range| {
        let decisions = values[usize::try_from(range.start).expect("start")
            ..usize::try_from(range.end).expect("end")]
            .iter()
            .map(decision)
            .collect::<Result<Vec<_>, _>>()
            .expect("shard decisions");
        ShardOutput::new(&run, range, decisions).expect("shard output")
    });
    let mut merger = ShardMerger::new(&run, ranges.to_vec()).expect("shard merger");
    for output in outputs.into_iter().rev() {
        merger.merge(output.clone()).expect("shard merge");
        merger.merge(output).expect("idempotent shard merge");
    }
    merger
        .output_digest()
        .expect("complete shard digest")
        .as_bytes()
        .to_vec()
}

fn negative_dispositions() -> Vec<NegativeDisposition> {
    let adapter = tree::BinaryTree::current();
    let authority = tree::authority();
    let checkpoint =
        TreeReplayCheckpoint::decode(PINNED_CHECKPOINT, &authority).expect("pinned checkpoint");
    let variants = [
        (
            "wrong-request",
            "domain-parity/tree-schema/v1",
            manifest::ROOT_STATE_IDENTITY,
            "domain-parity/two-proof-steps/v1",
            "domain-parity/wrong-request/v1",
        ),
        (
            "wrong-capability",
            "domain-parity/tree-schema/v1",
            manifest::ROOT_STATE_IDENTITY,
            "domain-parity/foreign-capability/v1",
            "domain-parity/tree-request/v1",
        ),
        (
            "wrong-revision",
            "domain-parity/tree-schema/v1",
            "domain-parity/root-state/v2",
            "domain-parity/two-proof-steps/v1",
            "domain-parity/tree-request/v1",
        ),
        (
            "wrong-schema",
            "domain-parity/tree-schema/v2",
            manifest::ROOT_STATE_IDENTITY,
            "domain-parity/two-proof-steps/v1",
            "domain-parity/tree-request/v1",
        ),
        (
            "unsupported",
            "domain-parity/tree-schema/v1",
            manifest::ROOT_STATE_IDENTITY,
            "domain-parity/unsupported-capability/v9",
            "domain-parity/tree-request/v1",
        ),
    ];
    let mut dispositions = variants
        .into_iter()
        .map(|(scenario, schema, revision, capability, request)| {
            let run = tree::run(schema, revision, capability, request);
            let result = constraint_solver_core::resume_tree_until(
                &adapter,
                &run,
                &authority,
                &Vec::new(),
                &(),
                &checkpoint,
                1,
            );
            let TreeRunDisposition::Failed(error) = result else {
                panic!("negative resume must fail closed");
            };
            NegativeDisposition {
                scenario,
                disposition: tree_error_disposition(&error),
            }
        })
        .collect::<Vec<_>>();
    let wrong_key = TreeReplayCheckpoint::decode(PINNED_CHECKPOINT, &tree::wrong_authority())
        .expect_err("wrong key must fail authentication");
    dispositions.push(NegativeDisposition {
        scenario: "wrong-key",
        disposition: tree_error_disposition(&wrong_key),
    });
    let mut corrupt_bytes = PINNED_CHECKPOINT.to_vec();
    let last = corrupt_bytes
        .len()
        .checked_sub(1)
        .expect("non-empty checkpoint");
    corrupt_bytes[last] ^= 1;
    let corrupt_error = TreeReplayCheckpoint::decode(&corrupt_bytes, &authority)
        .expect_err("corrupt checkpoint must fail closed");
    dispositions.push(NegativeDisposition {
        scenario: "corrupt",
        disposition: tree_error_disposition(&corrupt_error),
    });
    let incomplete_length = PINNED_CHECKPOINT
        .len()
        .checked_div(2)
        .expect("constant nonzero divisor");
    let incomplete =
        TreeReplayCheckpoint::decode(&PINNED_CHECKPOINT[..incomplete_length], &authority)
            .expect_err("incomplete checkpoint must fail closed");
    dispositions.push(NegativeDisposition {
        scenario: "incomplete",
        disposition: tree_error_disposition(&incomplete),
    });
    dispositions
}

const fn tree_error_disposition(error: &TreeExpansionError) -> &'static str {
    match error {
        TreeExpansionError::Domain { .. } => "Domain",
        TreeExpansionError::Application { .. } => "Application",
        TreeExpansionError::Isolation { .. } => "Isolation",
        TreeExpansionError::InvalidComposition => "InvalidComposition",
        TreeExpansionError::ArithmeticOverflow => "ArithmeticOverflow",
        TreeExpansionError::ReplayEvidence { .. } => "ReplayEvidence",
    }
}
