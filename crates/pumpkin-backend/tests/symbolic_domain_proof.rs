// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Live Pumpkin symbolic proof and replay fixtures.
#![expect(clippy::expect_used, reason = "fixtures")]

use constraint_solver_core::{
    CpConstraint, CpModel, CpObjectiveTerm, CpVariable, DomainClassification,
    DomainDimensionManifest, DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
    ExhaustivenessManifest, FeatureKey, FiniteSymbolicDimension, LnsOperatorId,
    OperatorExhaustivenessManifest, OperatorRegistry, OracleValidationContext,
    SymbolicObjectivePolicy, SymbolicTiePolicy, SymbolicVariableDomain,
    domain_enumeration::{
        ExhaustiveSymbolicProofChecker, RawSymbolicProofEvidence,
        StreamingSymbolicDomainProofBackend as _, SymbolicBlockingPolicy, SymbolicCpRequest,
        SymbolicDomainProofBackend as _, SymbolicOrderedProjection, SymbolicProjectionDecision,
        SymbolicProjectionEvaluator, SymbolicProofCheckpoint, SymbolicProofRunDisposition,
        SymbolicProofStreamRunDisposition, SymbolicReplayPolicy, SymbolicRequestRole,
        SymbolicValueBinding, ValidatedSymbolicCpRequest,
    },
};
use constraint_solver_pumpkin_backend::PumpkinSymbolicDomainProofBackend;

#[path = "support/symbolic_streaming.rs"]
mod symbolic_streaming;

use symbolic_streaming::{ProjectFirst, large_request};

fn manifest(tie_policy: SymbolicTiePolicy) -> ExhaustivenessManifest {
    let operator_id = LnsOperatorId::from("move");
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "schema/v1".to_owned(),
        operator_registry_identity: "registry/v1".to_owned(),
        model_state_identity: "state/v1".to_owned(),
        configuration_identity: "config/v1".to_owned(),
        work_policy_identity: "work/v1".to_owned(),
        generator_identity: "generator/v1".to_owned(),
        ordering_identity: "ordering/v1".to_owned(),
        deduplication_identity: "projection/v1".to_owned(),
        proof_checker_identity: "exhaustive-checker/v1".to_owned(),
        sampling_policy_identity: "sampling/v1".to_owned(),
        registry: OperatorRegistry {
            operator_ids: vec![operator_id.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id,
            dimensions: vec![DomainDimensionManifest {
                dimension_id: "position".to_owned(),
                classification: DomainClassification::FiniteSymbolic(FiniteSymbolicDimension {
                    variables: vec![
                        SymbolicVariableDomain {
                            variable_id: "x".to_owned(),
                            values: vec!["left".to_owned(), "right".to_owned()],
                        },
                        SymbolicVariableDomain {
                            variable_id: "lane".to_owned(),
                            values: vec!["near".to_owned(), "far".to_owned()],
                        },
                    ],
                    proof_system_identity: "cp/v1".to_owned(),
                    objective: Some(SymbolicObjectivePolicy {
                        objective_identity: "distance/v1".to_owned(),
                        tie_policy,
                    }),
                    domain_size_bound: 4,
                }),
            }],
        }],
    }
}

fn model(infeasible: bool) -> CpModel {
    let model = CpModel::new("move-position")
        .with_variable(CpVariable::new("x", vec![0, 1]))
        .with_variable(CpVariable::new("lane", vec![10, 20]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: "x".into(),
            target: 0,
            weight: 1,
            feature: FeatureKey::from("distance"),
        });
    if infeasible {
        model
            .with_constraint(CpConstraint::EqualsConstant {
                variable: "x".into(),
                value: 0,
            })
            .with_constraint(CpConstraint::EqualsConstant {
                variable: "x".into(),
                value: 1,
            })
    } else {
        model
    }
}

fn request(
    role: SymbolicRequestRole,
    tie_policy: SymbolicTiePolicy,
    infeasible: bool,
) -> ValidatedSymbolicCpRequest {
    let manifest = manifest(tie_policy);
    let context =
        OracleValidationContext::new(&manifest, "root/state", "seed:7/stream:proof/cursor:0")
            .expect("context");
    SymbolicCpRequest::new(
        &manifest,
        &context,
        DomainScope::new("move", "position").expect("scope"),
        model(infeasible),
        vec![
            SymbolicValueBinding::new("x", "x", [("left", 0), ("right", 1)]),
            SymbolicValueBinding::new("lane", "lane", [("near", 10), ("far", 20)]),
        ],
        role,
        vec!["x".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("canonical-assignment/v1").expect("replay"),
    )
    .validate()
    .expect("request")
}

#[derive(Clone, Copy)]
struct ProjectX;

impl SymbolicProjectionEvaluator for ProjectX {
    fn identity(&self) -> &str {
        "projection/v1"
    }

    fn evaluate(&self, projection: &SymbolicOrderedProjection) -> SymbolicProjectionDecision {
        SymbolicProjectionDecision::Candidate {
            fingerprint: projection
                .value("x")
                .expect("projected x")
                .as_bytes()
                .to_vec(),
        }
    }
}

fn exhaust(
    request: &ValidatedSymbolicCpRequest,
    checkpoint: Option<&SymbolicProofCheckpoint>,
    work_limit: u64,
) -> SymbolicProofRunDisposition {
    PumpkinSymbolicDomainProofBackend
        .run_symbolic_proof(request, checkpoint, work_limit)
        .expect("Pumpkin symbolic proof")
}

#[test]
fn pumpkin_proves_tied_value_projected_exhaustion_and_infeasibility() {
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectX);
    let value_request = request(
        SymbolicRequestRole::ValueOracle,
        SymbolicTiePolicy::AllOptimalTies,
        false,
    );
    let SymbolicProofRunDisposition::Exhausted(value_evidence) =
        exhaust(&value_request, None, u64::MAX)
    else {
        panic!("monolithic value proof must exhaust");
    };
    let value = checker
        .check(&value_request, &value_evidence)
        .expect("checked value");
    assert_eq!(value.accounting().legal_assignment_count, 4);

    let tree_request = request(
        SymbolicRequestRole::ExhaustiveTree,
        SymbolicTiePolicy::CanonicalRepresentative,
        false,
    );
    let SymbolicProofRunDisposition::Exhausted(tree_evidence) =
        exhaust(&tree_request, None, u64::MAX)
    else {
        panic!("tree proof must exhaust");
    };
    let tree = checker
        .check(&tree_request, &tree_evidence)
        .expect("checked exhaustion");
    assert_eq!(tree.accounting().retained_projection_count, 2);
    assert_eq!(tree.accounting().aliased_projection_count, 2);

    let empty_request = request(
        SymbolicRequestRole::ValueOracle,
        SymbolicTiePolicy::CanonicalRepresentative,
        true,
    );
    let SymbolicProofRunDisposition::Exhausted(empty_evidence) =
        exhaust(&empty_request, None, u64::MAX)
    else {
        panic!("infeasibility proof must exhaust");
    };
    let empty = checker
        .check(&empty_request, &empty_evidence)
        .expect("checked infeasibility");
    assert_eq!(empty.accounting().legal_assignment_count, 0);
}

#[test]
fn resumed_and_monolithic_certificates_are_semantically_identical() {
    let request = request(
        SymbolicRequestRole::ExhaustiveTree,
        SymbolicTiePolicy::CanonicalRepresentative,
        false,
    );
    let SymbolicProofRunDisposition::Paused(checkpoint) = exhaust(&request, None, 2) else {
        panic!("bounded proof must pause");
    };
    let encoded = checkpoint.encode().expect("checkpoint encoding");
    let decoded = SymbolicProofCheckpoint::decode(&encoded).expect("checkpoint decoding");
    let SymbolicProofRunDisposition::Exhausted(resumed_evidence) =
        exhaust(&request, Some(&decoded), u64::MAX)
    else {
        panic!("resumed proof must exhaust");
    };
    let SymbolicProofRunDisposition::Exhausted(monolithic_evidence) =
        exhaust(&request, None, u64::MAX)
    else {
        panic!("monolithic proof must exhaust");
    };
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectX);
    let resumed = checker
        .check(&request, &resumed_evidence)
        .expect("resumed checked");
    let monolithic = checker
        .check(&request, &monolithic_evidence)
        .expect("monolithic checked");
    assert_eq!(resumed.certificate(), monolithic.certificate());
    assert_eq!(
        serde_json::to_vec(resumed.certificate()).expect("resumed JSON"),
        serde_json::to_vec(monolithic.certificate()).expect("monolithic JSON")
    );
}

#[test]
fn wrong_checker_and_interrupted_evidence_fail_closed() {
    let request = request(
        SymbolicRequestRole::ValueOracle,
        SymbolicTiePolicy::CanonicalRepresentative,
        false,
    );
    let SymbolicProofRunDisposition::Exhausted(evidence) = exhaust(&request, None, u64::MAX) else {
        panic!("proof must exhaust");
    };
    let wrong_checker = RawSymbolicProofEvidence::exhausted(
        &request,
        "pumpkin",
        "foreign-checker/v1",
        evidence.assignments().to_vec(),
    )
    .expect("raw evidence");
    ExhaustiveSymbolicProofChecker::new(ProjectX)
        .check(&request, &wrong_checker)
        .expect_err("wrong checker must fail");
    let interrupted = RawSymbolicProofEvidence::interrupted(
        &request,
        "pumpkin",
        request.checker_identity(),
        evidence.assignments()[..1].to_vec(),
    )
    .expect("raw interruption");
    ExhaustiveSymbolicProofChecker::new(ProjectX)
        .check(&request, &interrupted)
        .expect_err("interruption must fail");
}

#[test]
fn streaming_checker_matches_legacy_and_resumes_with_bounded_cursor() {
    let request = request(
        SymbolicRequestRole::ExhaustiveTree,
        SymbolicTiePolicy::CanonicalRepresentative,
        false,
    );
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectX);
    let monolithic = checker
        .check_stream(&PumpkinSymbolicDomainProofBackend, &request, None, u64::MAX)
        .unwrap_or_else(|error| panic!("streaming proof: {error:?}"));
    let SymbolicProofRunDisposition::Paused(checkpoint) = exhaust(&request, None, 2) else {
        panic!("bounded proof must pause");
    };
    assert_eq!(checkpoint.emitted_count(), 2);
    assert!(checkpoint.last_assignment().is_some());
    let encoded = checkpoint.encode().expect("checkpoint encoding");
    assert!(!String::from_utf8_lossy(&encoded).contains("assignments"));
    let resumed = checker
        .check_stream(
            &PumpkinSymbolicDomainProofBackend,
            &request,
            Some(&checkpoint),
            u64::MAX,
        )
        .expect("resumed streaming proof");
    assert_eq!(monolithic.certificate(), resumed.certificate());
    assert_eq!(monolithic.accounting(), resumed.accounting());
}

#[test]
fn public_checkpoint_constructor_round_trips_and_resumes_empty_and_nonempty_prefixes() {
    let request = request(
        SymbolicRequestRole::ExhaustiveTree,
        SymbolicTiePolicy::CanonicalRepresentative,
        false,
    );
    let SymbolicProofRunDisposition::Exhausted(evidence) = exhaust(&request, None, u64::MAX) else {
        panic!("fixture proof must exhaust");
    };
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectX);
    for assignments in [Vec::new(), evidence.assignments()[..2].to_vec()] {
        let checkpoint =
            SymbolicProofCheckpoint::new(&request, "pumpkin", assignments).expect("checkpoint");
        let encoded = checkpoint.encode().expect("encoded checkpoint");
        let decoded = SymbolicProofCheckpoint::decode(&encoded).expect("decoded checkpoint");
        let checked = checker
            .check_stream(
                &PumpkinSymbolicDomainProofBackend,
                &request,
                Some(&decoded),
                u64::MAX,
            )
            .expect("resumed public checkpoint");
        assert_eq!(checked.accounting().legal_assignment_count, 4);
    }
}

#[test]
fn large_stream_uses_constant_cursor_and_matches_independent_oracle() {
    let large = large_request(false);
    let first = PumpkinSymbolicDomainProofBackend
        .run_symbolic_proof_stream(&large, None, 1_024, &mut |_assignment| Ok(()))
        .expect("first nonretaining stream");
    let SymbolicProofStreamRunDisposition::Paused(first_checkpoint) = first else {
        panic!("large bounded proof must pause");
    };
    let second = PumpkinSymbolicDomainProofBackend
        .run_symbolic_proof_stream(&large, None, 2_048, &mut |_assignment| Ok(()))
        .expect("second nonretaining stream");
    let SymbolicProofStreamRunDisposition::Paused(second_checkpoint) = second else {
        panic!("large bounded proof must pause");
    };
    assert_eq!(first_checkpoint.emitted_count(), 1_024);
    assert_eq!(second_checkpoint.emitted_count(), 2_048);
    let first_size = first_checkpoint.encode().expect("first checkpoint").len();
    let second_size = second_checkpoint.encode().expect("second checkpoint").len();
    assert!(
        second_size <= first_size.saturating_add(128),
        "checkpoint size must remain cursor-bounded: {first_size} -> {second_size}"
    );
    let (checked, stats) = ExhaustiveSymbolicProofChecker::new(ProjectFirst)
        .check_stream_with_stats(&PumpkinSymbolicDomainProofBackend, &large, None, u64::MAX)
        .expect("large stream proof");
    assert_eq!(checked.accounting().legal_assignment_count, 4_u64.pow(6));
    assert_eq!(stats.max_assignments_retained, 2);
    assert_eq!(stats.max_projection_fingerprints, 4);

    let small_request = request(
        SymbolicRequestRole::ExhaustiveTree,
        SymbolicTiePolicy::CanonicalRepresentative,
        false,
    );
    let SymbolicProofRunDisposition::Exhausted(small_evidence) =
        exhaust(&small_request, None, u64::MAX)
    else {
        panic!("small eager proof must exhaust");
    };
    let small_checker = ExhaustiveSymbolicProofChecker::new(ProjectX);
    let eager = small_checker
        .check(&small_request, &small_evidence)
        .expect("small eager oracle");
    let streamed = small_checker
        .check_stream(
            &PumpkinSymbolicDomainProofBackend,
            &small_request,
            None,
            u64::MAX,
        )
        .expect("small streaming oracle");
    assert_eq!(eager.certificate(), streamed.certificate());
    assert_eq!(eager.accounting(), streamed.accounting());
}

#[test]
fn fully_infeasible_large_product_is_checked_iteratively() {
    let request = large_request(true);
    let (checked, stats) = ExhaustiveSymbolicProofChecker::new(ProjectFirst)
        .check_stream_with_stats(&PumpkinSymbolicDomainProofBackend, &request, None, u64::MAX)
        .expect("fully infeasible streaming proof");
    assert_eq!(checked.accounting().legal_assignment_count, 0);
    assert_eq!(stats.max_assignments_retained, 0);
    assert_eq!(stats.max_projection_fingerprints, 0);
}
