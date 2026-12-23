// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Live Pumpkin symbolic proof fixture shared by native and browser tests.

use constraint_solver_core::{
    CpModel, CpObjectiveTerm, CpVariable, DomainClassification, DomainDimensionManifest,
    DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, ExhaustivenessManifest, FeatureKey,
    FiniteSymbolicDimension, LnsOperatorId, OperatorExhaustivenessManifest, OperatorRegistry,
    OracleValidationContext, SymbolicObjectivePolicy, SymbolicTiePolicy, SymbolicVariableDomain,
    domain_enumeration::{
        ExhaustiveSymbolicProofChecker, SymbolicAssignmentRejection, SymbolicBlockingPolicy,
        SymbolicCpRequest, SymbolicDomainProofBackend as _, SymbolicOrderedProjection,
        SymbolicProjectionDecision, SymbolicProjectionEvaluator, SymbolicProofRunDisposition,
        SymbolicReplayPolicy, SymbolicRequestRole, SymbolicValueBinding,
    },
};
use constraint_solver_pumpkin_backend::PumpkinSymbolicDomainProofBackend;

const PROJECTION_IDENTITY: &str = "domain-parity/projection/v1";
const CHECKER_IDENTITY: &str = "domain-parity/symbolic-checker/v1";

pub(super) fn checked_symbolic_bytes() -> Vec<u8> {
    let manifest = manifest();
    let context = OracleValidationContext::new(
        &manifest,
        "domain-parity/symbolic-root/v1",
        "seed:126/stream:symbolic/cursor:0",
    )
    .expect("symbolic context");
    let request = request(&manifest, &context);
    let SymbolicProofRunDisposition::Exhausted(monolithic_evidence) =
        PumpkinSymbolicDomainProofBackend
            .run_symbolic_proof(&request, None, u64::MAX)
            .expect("monolithic Pumpkin proof")
    else {
        panic!("unbounded proof must exhaust");
    };
    let SymbolicProofRunDisposition::Paused(checkpoint) = PumpkinSymbolicDomainProofBackend
        .run_symbolic_proof(&request, None, 2)
        .expect("bounded Pumpkin proof")
    else {
        panic!("bounded proof must pause");
    };
    let encoded = checkpoint.encode().expect("symbolic checkpoint");
    let decoded =
        constraint_solver_core::SymbolicProofCheckpoint::decode(&encoded).expect("checkpoint");
    let SymbolicProofRunDisposition::Exhausted(resumed_evidence) =
        PumpkinSymbolicDomainProofBackend
            .run_symbolic_proof(&request, Some(&decoded), u64::MAX)
            .expect("resumed Pumpkin proof")
    else {
        panic!("resumed proof must exhaust");
    };
    let checker = ExhaustiveSymbolicProofChecker::new(ProjectMove);
    let monolithic = checker
        .check(&request, &monolithic_evidence)
        .expect("checked monolithic evidence");
    let resumed = checker
        .check(&request, &resumed_evidence)
        .expect("checked resumed evidence");
    assert_eq!(monolithic.certificate(), resumed.certificate());
    assert_eq!(
        (
            monolithic.accounting().legal_assignment_count,
            monolithic.accounting().retained_projection_count,
            monolithic.accounting().rejected_projection_count,
            monolithic.accounting().aliased_projection_count,
        ),
        (4, 2, 1, 1)
    );
    let certified = constraint_solver_core::CompletionOracle::new()
        .certify_checked_symbolic(&context, monolithic)
        .expect("checked symbolic certificate");
    serde_json::to_vec(certified.evidence()).expect("canonical symbolic certificate")
}

fn manifest() -> ExhaustivenessManifest {
    let operator_id = LnsOperatorId::from("move");
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "domain-parity/symbolic-schema/v1".to_owned(),
        operator_registry_identity: "domain-parity/symbolic-registry/v1".to_owned(),
        model_state_identity: "domain-parity/symbolic-state/v1".to_owned(),
        configuration_identity: "domain-parity/symbolic-config/v1".to_owned(),
        work_policy_identity: "domain-parity/full-assignment/v1".to_owned(),
        generator_identity: "domain-parity/symbolic-generator/v1".to_owned(),
        ordering_identity: "domain-parity/canonical-assignment/v1".to_owned(),
        deduplication_identity: PROJECTION_IDENTITY.to_owned(),
        proof_checker_identity: CHECKER_IDENTITY.to_owned(),
        sampling_policy_identity: "domain-parity/no-sampling/v1".to_owned(),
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
                    proof_system_identity: "pumpkin/v1".to_owned(),
                    objective: Some(SymbolicObjectivePolicy {
                        objective_identity: "domain-parity/distance/v1".to_owned(),
                        tie_policy: SymbolicTiePolicy::CanonicalRepresentative,
                    }),
                    domain_size_bound: 4,
                }),
            }],
        }],
    }
}

fn request(
    manifest: &ExhaustivenessManifest,
    context: &OracleValidationContext,
) -> constraint_solver_core::ValidatedSymbolicCpRequest {
    let model = CpModel::new("domain-parity-position")
        .with_variable(CpVariable::new("x", vec![0, 1]))
        .with_variable(CpVariable::new("lane", vec![10, 20]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: "x".into(),
            target: 0,
            weight: 1,
            feature: FeatureKey::from("distance"),
        });
    SymbolicCpRequest::new(
        manifest,
        context,
        DomainScope::new("move", "position").expect("scope"),
        model,
        vec![
            SymbolicValueBinding::new("x", "x", [("left", 0), ("right", 1)]),
            SymbolicValueBinding::new("lane", "lane", [("near", 10), ("far", 20)]),
        ],
        SymbolicRequestRole::ExhaustiveTree,
        vec!["x".to_owned(), "lane".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("domain-parity/replay/v1").expect("replay policy"),
    )
    .validate()
    .expect("validated symbolic request")
}

#[derive(Clone, Copy)]
struct ProjectMove;

impl SymbolicProjectionEvaluator for ProjectMove {
    fn identity(&self) -> &str {
        PROJECTION_IDENTITY
    }

    fn reject_full_assignment(
        &self,
        assignment: &std::collections::BTreeMap<String, String>,
    ) -> Option<SymbolicAssignmentRejection> {
        (assignment["x"] == "right" && assignment["lane"] == "far").then(|| {
            SymbolicAssignmentRejection {
                code: "blocked-right-far".to_owned(),
                evidence: b"hard-layout-conflict".to_vec(),
            }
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
