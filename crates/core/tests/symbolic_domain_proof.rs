// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent symbolic-domain proof fixtures.
#![expect(clippy::expect_used, reason = "fixtures")]

use std::collections::BTreeMap;

use constraint_solver_core::{
    CompletionCertificate, CpAssignment, CpConstraint, CpModel, CpObjectiveTerm, CpVariable,
    DomainClassification, DomainDimensionManifest, DomainScope,
    EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, ExhaustivenessManifest, FeatureKey,
    FiniteSymbolicDimension, LnsOperatorId, OperatorExhaustivenessManifest, OperatorRegistry,
    OracleValidationContext, SymbolicObjectivePolicy, SymbolicTiePolicy, SymbolicVariableDomain,
    domain_enumeration::{
        ExhaustiveSymbolicProofChecker, RawSymbolicAssignment, RawSymbolicProofEvidence,
        RawSymbolicProofStreamEvidence, StreamingSymbolicDomainProofBackend,
        SymbolicAssignmentRejection, SymbolicBlockingPolicy, SymbolicCpRequest,
        SymbolicDomainProofBackend, SymbolicOrderedProjection, SymbolicProjectionDecision,
        SymbolicProjectionEvaluator, SymbolicProofBackendError, SymbolicProofCheckError,
        SymbolicProofCheckpoint, SymbolicProofRunDisposition, SymbolicProofStreamDigest,
        SymbolicProofStreamRunDisposition, SymbolicReplayPolicy, SymbolicRequestRole,
        SymbolicRequestValidationError, SymbolicValueBinding, ValidatedSymbolicCpRequest,
    },
};

#[path = "support/symbolic_streaming_adversarial.rs"]
mod symbolic_streaming_adversarial;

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

fn model() -> CpModel {
    CpModel::new("move-position")
        .with_variable(CpVariable::new("x", vec![0, 1]))
        .with_variable(CpVariable::new("lane", vec![10, 20]))
        .with_constraint(CpConstraint::NotEqual {
            left: "x".into(),
            right: "lane".into(),
        })
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: "x".into(),
            target: 0,
            weight: 1,
            feature: FeatureKey::from("distance"),
        })
}

fn request(
    role: SymbolicRequestRole,
) -> constraint_solver_core::domain_enumeration::ValidatedSymbolicCpRequest {
    let manifest = manifest(SymbolicTiePolicy::AllOptimalTies);
    let context =
        OracleValidationContext::new(&manifest, "root/state", "seed:7/stream:proof/cursor:0")
            .expect("context");
    SymbolicCpRequest::new(
        &manifest,
        &context,
        DomainScope::new("move", "position").expect("scope"),
        model(),
        bindings(),
        role,
        vec!["x".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("canonical-assignment/v1").expect("replay"),
    )
    .validate()
    .expect("validated symbolic request")
}

fn bindings() -> Vec<SymbolicValueBinding> {
    vec![
        SymbolicValueBinding::new("x", "x", [("left", 0), ("right", 1)]),
        SymbolicValueBinding::new("lane", "lane", [("near", 10), ("far", 20)]),
    ]
}

fn assignment(x: i64, lane: i64) -> CpAssignment {
    let mut assignment = CpAssignment::default();
    assignment.insert("x".into(), x);
    assignment.insert("lane".into(), lane);
    assignment
}

fn raw_assignments() -> Vec<RawSymbolicAssignment> {
    raw_for(
        &model(),
        [
            assignment(0, 10),
            assignment(0, 20),
            assignment(1, 10),
            assignment(1, 20),
        ],
    )
}

fn raw_for(
    model: &CpModel,
    assignments: impl IntoIterator<Item = CpAssignment>,
) -> Vec<RawSymbolicAssignment> {
    assignments
        .into_iter()
        .map(|assignment| {
            let score = model
                .score_assignment(&assignment)
                .expect("score")
                .evaluated(constraint_solver_core::EvaluationStatus::ModelFeasible);
            RawSymbolicAssignment { assignment, score }
        })
        .collect()
}

#[derive(Clone, Copy)]
struct RejectFarLane;

impl SymbolicProjectionEvaluator for RejectFarLane {
    fn identity(&self) -> &str {
        "projection/v1"
    }

    fn reject_full_assignment(
        &self,
        assignment: &BTreeMap<String, String>,
    ) -> Option<SymbolicAssignmentRejection> {
        (assignment["lane"] == "far").then(|| SymbolicAssignmentRejection {
            code: "far-lane-disabled".to_owned(),
            evidence: assignment["x"].as_bytes().to_vec(),
        })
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

#[test]
fn independent_checker_recomputes_value_and_projected_exhaustion() {
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectX);
    let value_request = request(SymbolicRequestRole::ValueOracle);
    let value_evidence = RawSymbolicProofEvidence::exhausted(
        &value_request,
        "pumpkin",
        "exhaustive-checker/v1",
        raw_assignments(),
    )
    .expect("raw evidence");
    let value = checker
        .check(&value_request, &value_evidence)
        .expect("checked value proof");
    assert_eq!(value.accounting().legal_assignment_count, 4);
    assert_eq!(value.accounting().retained_projection_count, 2);
    assert_eq!(value.accounting().aliased_projection_count, 2);

    let exhaustion_request = request(SymbolicRequestRole::ExhaustiveTree);
    let exhaustion_evidence = RawSymbolicProofEvidence::exhausted(
        &exhaustion_request,
        "pumpkin",
        "exhaustive-checker/v1",
        raw_assignments(),
    )
    .expect("raw evidence");
    let exhaustion = checker
        .check(&exhaustion_request, &exhaustion_evidence)
        .expect("checked exhaustion");
    assert_eq!(exhaustion.action_count(), Some(2));
    assert_ne!(
        value.certificate(),
        exhaustion.certificate(),
        "value and transition authority remain distinct"
    );
}

#[test]
fn checker_rejects_truncated_corrupt_and_non_optimal_evidence() {
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectX);
    let request = request(SymbolicRequestRole::ValueOracle);
    let interrupted = RawSymbolicProofEvidence::interrupted(
        &request,
        "pumpkin",
        "exhaustive-checker/v1",
        raw_assignments()[..2].to_vec(),
    )
    .expect("raw interrupted evidence");
    checker
        .check(&request, &interrupted)
        .expect_err("interruption is never terminal authority");

    let mut incomplete_assignments = raw_assignments();
    incomplete_assignments.pop();
    let corrupt = RawSymbolicProofEvidence::exhausted(
        &request,
        "pumpkin",
        "exhaustive-checker/v1",
        incomplete_assignments,
    )
    .expect("raw corrupt evidence");
    checker
        .check(&request, &corrupt)
        .expect_err("missing legal assignment must fail");
}

#[test]
fn checked_certificate_is_independent_of_backend_assignment_order() {
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectX);
    let request = request(SymbolicRequestRole::ExhaustiveTree);
    let canonical = raw_assignments();
    let mut reversed = canonical.clone();
    reversed.reverse();
    let first = checker
        .check(
            &request,
            &RawSymbolicProofEvidence::exhausted(
                &request,
                "pumpkin",
                "exhaustive-checker/v1",
                canonical,
            )
            .expect("canonical evidence"),
        )
        .expect("canonical proof");
    let second = checker
        .check(
            &request,
            &RawSymbolicProofEvidence::exhausted(
                &request,
                "pumpkin",
                "exhaustive-checker/v1",
                reversed,
            )
            .expect("reordered evidence"),
        )
        .expect("reordered proof");

    assert_eq!(first.certificate(), second.certificate());
}

#[test]
fn request_rejects_context_validated_for_another_manifest() {
    let original = manifest(SymbolicTiePolicy::AllOptimalTies);
    let foreign_context =
        OracleValidationContext::new(&original, "root/state", "seed:7/stream:proof/cursor:0")
            .expect("foreign context");
    let mut mutated = original;
    mutated.configuration_identity = "config/v2".to_owned();
    let result = SymbolicCpRequest::new(
        &mutated,
        &foreign_context,
        DomainScope::new("move", "position").expect("scope"),
        model(),
        bindings(),
        SymbolicRequestRole::ValueOracle,
        vec!["x".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("canonical-assignment/v1").expect("replay"),
    )
    .validate();
    assert!(matches!(
        result,
        Err(SymbolicRequestValidationError::ContextManifestMismatch)
    ));
}

#[test]
fn unique_optimum_is_recomputed_from_every_legal_assignment() {
    let manifest = manifest(SymbolicTiePolicy::AllOptimalTies);
    let context =
        OracleValidationContext::new(&manifest, "root/state", "seed:7/stream:proof/cursor:0")
            .expect("context");
    let unique_model = model().with_constraint(CpConstraint::EqualsConstant {
        variable: "lane".into(),
        value: 10,
    });
    let request = SymbolicCpRequest::new(
        &manifest,
        &context,
        DomainScope::new("move", "position").expect("scope"),
        unique_model.clone(),
        bindings(),
        SymbolicRequestRole::ValueOracle,
        vec!["x".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("canonical-assignment/v1").expect("replay"),
    )
    .validate()
    .expect("request");
    let evidence = RawSymbolicProofEvidence::exhausted(
        &request,
        "pumpkin",
        request.checker_identity(),
        raw_for(&unique_model, [assignment(0, 10), assignment(1, 10)]),
    )
    .expect("evidence");
    let checked = ExhaustiveSymbolicProofChecker::new(ProjectX)
        .check(&request, &evidence)
        .expect("unique optimum");
    assert!(matches!(
        checked.certificate(),
        CompletionCertificate::SymbolicValueOptimality(_)
    ));
    assert_eq!(checked.accounting().legal_assignment_count, 2);
}

#[test]
fn semantic_rejections_remain_in_authoritative_exhaustion_accounting() {
    let request = request(SymbolicRequestRole::ExhaustiveTree);
    let evidence = RawSymbolicProofEvidence::exhausted(
        &request,
        "pumpkin",
        request.checker_identity(),
        raw_assignments(),
    )
    .expect("evidence");
    let checked = ExhaustiveSymbolicProofChecker::new(RejectFarLane)
        .check(&request, &evidence)
        .expect("checked projections");
    let CompletionCertificate::SymbolicAllLegalAssignments(certificate) = checked.certificate()
    else {
        panic!("expected projected exhaustion certificate");
    };
    assert_eq!(certificate.full_assignment_count, 4);
    assert_eq!(certificate.retained_projection_count, 2);
    assert_eq!(certificate.rejected_projection_count, 2);
    assert_eq!(certificate.aliased_projection_count, 0);
    assert_ne!(
        certificate.full_assignment_digest,
        certificate.projection_digest
    );
    assert_ne!(certificate.retained_projection_digest.as_bytes(), &[0; 32]);
    assert_ne!(
        certificate.projection_digest.as_bytes(),
        certificate.retained_projection_digest.as_bytes()
    );
}

#[test]
fn projection_variables_must_follow_declared_binding_order() {
    let manifest = manifest(SymbolicTiePolicy::AllOptimalTies);
    let context =
        OracleValidationContext::new(&manifest, "root/state", "seed:7/stream:proof/cursor:0")
            .expect("context");
    let result = SymbolicCpRequest::new(
        &manifest,
        &context,
        DomainScope::new("move", "position").expect("scope"),
        model(),
        bindings(),
        SymbolicRequestRole::ExhaustiveTree,
        vec!["lane".to_owned(), "x".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("canonical-assignment/v1").expect("replay"),
    )
    .validate();
    assert!(matches!(
        result,
        Err(SymbolicRequestValidationError::InvalidProjection)
    ));
}
