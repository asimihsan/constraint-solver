// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Aggregate/hybrid constituent-kind authority fixtures.
#![expect(clippy::expect_used, reason = "fixtures")]

use constraint_solver_core::{
    AggregateConstituentKind, CompletionCertificate, CompletionCertificationError,
    CompletionOracle, CpAssignment, CpConstraint, CpModel, CpVariable, DomainClassification,
    DomainDimensionManifest, DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
    ExhaustiveSymbolicProofChecker, ExhaustivenessManifest, FiniteSymbolicDimension,
    LnsDecisionExecutionContext, LnsOperatorAction, LnsOperatorId, LnsStepDecisionIdentity,
    OperatorExhaustivenessManifest, OperatorRegistry, OracleValidationContext,
    PredecisionFactoredDomain, PredecisionFactoredVariable, PredecisionStateRef,
    RawSymbolicAssignment, RawSymbolicProofEvidence, SamplingStratum, SearchStateVisitId,
    SearchStateVisitIdentity, StratificationPolicy, SymbolicBlockingPolicy, SymbolicCpRequest,
    SymbolicObjectivePolicy, SymbolicOrderedProjection, SymbolicProjectionDecision,
    SymbolicProjectionEvaluator, SymbolicReplayPolicy, SymbolicRequestRole, SymbolicTiePolicy,
    SymbolicVariableDomain, enumerate_stratified,
};

#[derive(Clone, Copy)]
struct Projection;

impl SymbolicProjectionEvaluator for Projection {
    fn identity(&self) -> &str {
        "dedup/v1"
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

fn manifest() -> ExhaustivenessManifest {
    let operator_id = LnsOperatorId::from("operator-a");
    let symbolic = |dimension_id: &str| DomainDimensionManifest {
        dimension_id: dimension_id.to_owned(),
        classification: DomainClassification::FiniteSymbolic(FiniteSymbolicDimension {
            variables: vec![SymbolicVariableDomain {
                variable_id: "x".to_owned(),
                values: vec!["0".to_owned(), "1".to_owned()],
            }],
            proof_system_identity: "proof/v1".to_owned(),
            objective: Some(SymbolicObjectivePolicy {
                objective_identity: "objective/v1".to_owned(),
                tie_policy: SymbolicTiePolicy::AllOptimalTies,
            }),
            domain_size_bound: 2,
        }),
    };
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "schema/v1".to_owned(),
        operator_registry_identity: "registry/v1".to_owned(),
        model_state_identity: "model/v1".to_owned(),
        configuration_identity: "config/v1".to_owned(),
        work_policy_identity: "work/v1".to_owned(),
        generator_identity: "generator/v1".to_owned(),
        ordering_identity: "ordering/v1".to_owned(),
        deduplication_identity: "dedup/v1".to_owned(),
        proof_checker_identity: "checker/v1".to_owned(),
        sampling_policy_identity: "sampling/v1".to_owned(),
        registry: OperatorRegistry {
            operator_ids: vec![operator_id.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id,
            dimensions: vec![
                symbolic("all"),
                symbolic("empty"),
                sampled_dimension("sample-a"),
                sampled_dimension("sample-b"),
            ],
        }],
    }
}

fn sampled_dimension(dimension_id: &str) -> DomainDimensionManifest {
    DomainDimensionManifest {
        dimension_id: dimension_id.to_owned(),
        classification: DomainClassification::Unbounded {
            reason: "unbounded".to_owned(),
            stratification: StratificationPolicy {
                policy_identity: "strata/v1".to_owned(),
                strata: vec![SamplingStratum {
                    identity: "low".to_owned(),
                    requested_count: 1,
                }],
            },
        },
    }
}

fn context(manifest: &ExhaustivenessManifest) -> OracleValidationContext {
    OracleValidationContext::new(manifest, "state/root", "seed:7/stream:0").expect("context")
}

fn predecision_state() -> PredecisionStateRef {
    let coordinate = LnsStepDecisionIdentity {
        run_id: "run:multi-symbolic".into(),
        outer_iteration: 0,
        execution: LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
    };
    PredecisionStateRef::from_canonical_bytes(
        b"state:multi-symbolic",
        "policy:v1",
        "domain:v1",
        SearchStateVisitIdentity {
            run_id: coordinate.run_id.clone(),
            ordinal: SearchStateVisitId(0),
        },
        coordinate,
    )
    .expect("predecision state")
}

fn scope(dimension: &str) -> DomainScope {
    DomainScope::new("operator-a", dimension).expect("scope")
}

fn model(infeasible: bool) -> CpModel {
    let mut model = CpModel::new(if infeasible { "empty" } else { "all" })
        .with_variable(CpVariable::new("x", vec![0, 1]));
    if infeasible {
        model = model
            .with_constraint(CpConstraint::EqualsConstant {
                variable: "x".into(),
                value: 0,
            })
            .with_constraint(CpConstraint::EqualsConstant {
                variable: "x".into(),
                value: 1,
            });
    }
    model
}

fn request(
    manifest: &ExhaustivenessManifest,
    context: &OracleValidationContext,
    dimension: &str,
    model: CpModel,
    role: SymbolicRequestRole,
) -> constraint_solver_core::ValidatedSymbolicCpRequest {
    SymbolicCpRequest::new(
        manifest,
        context,
        scope(dimension),
        model,
        vec![constraint_solver_core::SymbolicValueBinding::new(
            "x",
            "x",
            [("0", 0), ("1", 1)],
        )],
        role,
        vec!["x".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("replay/v1").expect("replay"),
    )
    .validate()
    .expect("request")
}

fn raw_assignments(model: &CpModel) -> Vec<RawSymbolicAssignment> {
    [0_i64, 1]
        .into_iter()
        .map(|value| {
            let mut assignment = CpAssignment::default();
            assignment.insert("x".into(), value);
            let score = model
                .score_assignment(&assignment)
                .expect("score")
                .evaluated(constraint_solver_core::EvaluationStatus::ModelFeasible);
            RawSymbolicAssignment { assignment, score }
        })
        .collect()
}

fn sampled_certificate(
    oracle: CompletionOracle,
    context: &OracleValidationContext,
    dimension: &str,
    item: u8,
) -> constraint_solver_core::ValidatedCompletionCertificate {
    oracle
        .certify_sampled(
            context,
            enumerate_stratified(
                scope(dimension),
                vec![SamplingStratum {
                    identity: "low".to_owned(),
                    requested_count: 1,
                }],
                [("low".to_owned(), item)],
                |value| vec![*value],
            )
            .expect("sample"),
            format!("eligible/{dimension}"),
            "seed:7/stream:0",
        )
        .expect("sample certificate")
}

#[test]
fn hybrid_accepts_symbolic_exhaustion_and_preserves_constituent_kinds() {
    let value = manifest();
    let validation_context = context(&value);
    let oracle = CompletionOracle::new();
    let checker = ExhaustiveSymbolicProofChecker::new(Projection);
    let all_request = request(
        &value,
        &validation_context,
        "all",
        model(false),
        SymbolicRequestRole::ExhaustiveTree,
    );
    let all_evidence = RawSymbolicProofEvidence::exhausted(
        &all_request,
        "backend/v1",
        "checker/v1",
        raw_assignments(&model(false)),
    )
    .expect("all evidence");
    let all = oracle
        .certify_checked_symbolic(
            &validation_context,
            checker
                .check(&all_request, &all_evidence)
                .expect("all proof"),
        )
        .expect("all certificate");

    let empty_request = request(
        &value,
        &validation_context,
        "empty",
        model(true),
        SymbolicRequestRole::ExhaustiveTree,
    );
    let empty_evidence =
        RawSymbolicProofEvidence::exhausted(&empty_request, "backend/v1", "checker/v1", Vec::new())
            .expect("empty evidence");
    let empty = oracle
        .certify_checked_symbolic(
            &validation_context,
            checker
                .check(&empty_request, &empty_evidence)
                .expect("empty proof"),
        )
        .expect("empty certificate");

    let sampled = vec![
        sampled_certificate(oracle, &validation_context, "sample-a", 7),
        sampled_certificate(oracle, &validation_context, "sample-b", 8),
    ];
    let hybrid = oracle
        .certify_non_exhaustive_coverage(&validation_context, vec![all, empty], sampled)
        .expect("hybrid certificate");
    let CompletionCertificate::Hybrid(certificate) = hybrid.evidence() else {
        panic!("expected hybrid evidence");
    };
    assert_eq!(
        certificate
            .projection_claims
            .iter()
            .map(|claim| claim.kind)
            .collect::<Vec<_>>(),
        vec![
            AggregateConstituentKind::Symbolic,
            AggregateConstituentKind::Symbolic,
            AggregateConstituentKind::Sampled,
            AggregateConstituentKind::Sampled,
        ]
    );
    assert_eq!(certificate.sampled_certificate_digests.len(), 2);
    assert_eq!(certificate.sampled_action_count, 2);
    assert!(hybrid.into_disposition().is_none());
}

#[test]
fn hybrid_rejects_symbolic_value_optimality() {
    let value = manifest();
    let validation_context = context(&value);
    let oracle = CompletionOracle::new();
    let checker = ExhaustiveSymbolicProofChecker::new(Projection);
    let value_request = request(
        &value,
        &validation_context,
        "all",
        model(false),
        SymbolicRequestRole::ValueOracle,
    );
    let evidence = RawSymbolicProofEvidence::exhausted(
        &value_request,
        "backend/v1",
        "checker/v1",
        raw_assignments(&model(false)),
    )
    .expect("value evidence");
    let value_certificate = oracle
        .certify_checked_symbolic(
            &validation_context,
            checker
                .check(&value_request, &evidence)
                .expect("value proof"),
        )
        .expect("value certificate");
    let empty_request = request(
        &value,
        &validation_context,
        "empty",
        model(true),
        SymbolicRequestRole::ExhaustiveTree,
    );
    let empty_evidence =
        RawSymbolicProofEvidence::exhausted(&empty_request, "backend/v1", "checker/v1", Vec::new())
            .expect("empty evidence");
    let empty_certificate = oracle
        .certify_checked_symbolic(
            &validation_context,
            checker
                .check(&empty_request, &empty_evidence)
                .expect("empty proof"),
        )
        .expect("empty certificate");
    let sampled = vec![
        sampled_certificate(oracle, &validation_context, "sample-a", 7),
        sampled_certificate(oracle, &validation_context, "sample-b", 8),
    ];
    assert_eq!(
        oracle.certify_non_exhaustive_coverage(
            &validation_context,
            vec![value_certificate, empty_certificate],
            sampled,
        ),
        Err(CompletionCertificationError::WrongEvidenceVariant)
    );
}

#[test]
fn multi_dimension_symbolic_variables_retain_dimension_scope() {
    let value = manifest();
    let state = predecision_state();
    let validation_context =
        OracleValidationContext::for_predecision(&value, &state, "seed:7/stream:0")
            .expect("predecision context");
    let oracle = CompletionOracle::new();
    let checker = ExhaustiveSymbolicProofChecker::new(Projection);
    let all_request = request(
        &value,
        &validation_context,
        "all",
        model(false),
        SymbolicRequestRole::ExhaustiveTree,
    );
    let all_evidence = RawSymbolicProofEvidence::exhausted(
        &all_request,
        "backend/v1",
        "checker/v1",
        raw_assignments(&model(false)),
    )
    .expect("all evidence");
    let all = oracle
        .certify_checked_symbolic(
            &validation_context,
            checker
                .check(&all_request, &all_evidence)
                .expect("all proof"),
        )
        .expect("all certificate");
    let empty_request = request(
        &value,
        &validation_context,
        "empty",
        model(true),
        SymbolicRequestRole::ExhaustiveTree,
    );
    let empty_evidence =
        RawSymbolicProofEvidence::exhausted(&empty_request, "backend/v1", "checker/v1", Vec::new())
            .expect("empty evidence");
    let empty = oracle
        .certify_checked_symbolic(
            &validation_context,
            checker
                .check(&empty_request, &empty_evidence)
                .expect("empty proof"),
        )
        .expect("empty certificate");
    let sampled = vec![
        sampled_certificate(oracle, &validation_context, "sample-a", 7),
        sampled_certificate(oracle, &validation_context, "sample-b", 8),
    ];
    let hybrid = oracle
        .certify_non_exhaustive_coverage(&validation_context, vec![all, empty], sampled)
        .expect("hybrid certificate");
    let classification = value.validate().expect("classification");
    let domain = PredecisionFactoredDomain::certify_and_seal(
        &oracle,
        &validation_context,
        hybrid,
        state,
        LnsOperatorAction::new(
            "operator-a",
            constraint_solver_core::DestroyOperatorKind::domain("family:a"),
        ),
        value,
        classification,
        vec![
            PredecisionFactoredVariable {
                dimension_id: "all".into(),
                variable_id: "x".into(),
                values: vec!["0".into(), "1".into()],
            },
            PredecisionFactoredVariable {
                dimension_id: "empty".into(),
                variable_id: "x".into(),
                values: vec!["0".into(), "1".into()],
            },
        ],
        Vec::new(),
        Vec::new(),
    )
    .expect("dimension-scoped variables seal without a Cartesian expansion");
    assert_eq!(domain.retained_action_count, 4);
}
