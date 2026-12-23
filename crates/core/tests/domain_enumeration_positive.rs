// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Positive aggregate tree authority fixtures.
#![expect(
    clippy::expect_used,
    reason = "fixtures unwrap construction that is not under test"
)]

use constraint_solver_core::{
    AggregateConstituentKind, BoundaryFace, CertifiedActionDomain, CompletionCertificate,
    CompletionOracle, CpConstraint, CpModel, CpVariable, DomainClassification,
    DomainDimensionManifest, DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
    ExhaustiveSymbolicProofChecker, ExhaustivenessManifest, FacePortCounts,
    FiniteEnumeratedDimension, FiniteOccurrenceDecision, FiniteSymbolicDimension, FiniteTreeDepth,
    LnsOperatorId, OperatorExhaustivenessManifest, OperatorRegistry, OracleValidationContext,
    RawSymbolicProofEvidence, SamplingStratum, StratificationPolicy, SymbolicBlockingPolicy,
    SymbolicCpRequest, SymbolicOrderedProjection, SymbolicProjectionDecision,
    SymbolicProjectionEvaluator, SymbolicReplayPolicy, SymbolicRequestRole, SymbolicValueBinding,
    SymbolicVariableDomain, TreeExpansionAdapter, TreeNodeIdentity, TreePath,
    ValidatedCompletionCertificate, canonical_port_positions_by_face, enumerate_finite,
    enumerate_stratified, expand_tree,
};

#[test]
fn face_port_counts_are_independent_per_face() {
    let ports = canonical_port_positions_by_face(FacePortCounts::new(0, 1, 2, 3))
        .expect("valid independent counts");
    assert_eq!(
        ports
            .iter()
            .map(|port| (
                port.face,
                port.k,
                port.ordinal,
                port.value.numerator,
                port.value.denominator,
            ))
            .collect::<Vec<_>>(),
        vec![
            (BoundaryFace::South, 1, 1, 1, 2),
            (BoundaryFace::East, 2, 1, 1, 3),
            (BoundaryFace::East, 2, 2, 2, 3),
            (BoundaryFace::West, 3, 1, 1, 4),
            (BoundaryFace::West, 3, 2, 1, 2),
            (BoundaryFace::West, 3, 3, 3, 4),
        ]
    );
}

fn manifest(operators: Vec<OperatorExhaustivenessManifest>) -> ExhaustivenessManifest {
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
            operator_ids: operators
                .iter()
                .map(|operator| operator.operator_id.clone())
                .collect(),
        },
        operators,
    }
}

fn operator(id: &str, dimensions: Vec<DomainDimensionManifest>) -> OperatorExhaustivenessManifest {
    OperatorExhaustivenessManifest {
        operator_id: LnsOperatorId::from(id),
        dimensions,
    }
}

fn finite_dimension(id: &str, cardinality: u64) -> DomainDimensionManifest {
    DomainDimensionManifest {
        dimension_id: id.to_owned(),
        classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
            cardinality,
            value_source_identity: format!("{id}/source/v1"),
        }),
    }
}

fn sampled_dimension(id: &str) -> DomainDimensionManifest {
    DomainDimensionManifest {
        dimension_id: id.to_owned(),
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

fn symbolic_dimension(id: &str) -> DomainDimensionManifest {
    DomainDimensionManifest {
        dimension_id: id.to_owned(),
        classification: DomainClassification::FiniteSymbolic(FiniteSymbolicDimension {
            variables: vec![SymbolicVariableDomain {
                variable_id: "x".to_owned(),
                values: vec!["0".to_owned(), "1".to_owned()],
            }],
            proof_system_identity: "proof/v1".to_owned(),
            objective: None,
            domain_size_bound: 2,
        }),
    }
}

struct Projection;

impl SymbolicProjectionEvaluator for Projection {
    fn identity(&self) -> &str {
        "dedup/v1"
    }

    fn evaluate(&self, _projection: &SymbolicOrderedProjection) -> SymbolicProjectionDecision {
        SymbolicProjectionDecision::Candidate {
            fingerprint: Vec::new(),
        }
    }
}

struct StaticAdapter {
    context: OracleValidationContext,
    actions: Vec<u8>,
    certificate: ValidatedCompletionCertificate,
}

impl TreeExpansionAdapter for StaticAdapter {
    type State = ();
    type Action = u8;
    type Context = ();

    fn clone_state(&self, _state: &Self::State) -> Result<Self::State, String> {
        Ok(())
    }

    fn clone_context(&self, _context: &Self::Context) -> Result<Self::Context, String> {
        Ok(())
    }

    fn node_identity(
        &self,
        _state: &Self::State,
        _context: &Self::Context,
        path: &TreePath,
    ) -> Result<TreeNodeIdentity, String> {
        Ok(TreeNodeIdentity {
            state_identity: "state/root".to_owned(),
            budget_identity: "static-budget/v1".to_owned(),
            history_identity: "static-history/v1".to_owned(),
            rng_identity: "seed:7/stream:0".to_owned(),
            proof_session_identity: "static-proof/v1".to_owned(),
            manifest_identity: self.context.manifest_identity().clone(),
            path: path.clone(),
        })
    }

    fn validation_context(
        &self,
        _state: &Self::State,
        _context: &Self::Context,
        _path: &TreePath,
    ) -> Result<OracleValidationContext, String> {
        Ok(self.context.clone())
    }

    fn actions(
        &self,
        _state: &mut Self::State,
        _context: &mut Self::Context,
    ) -> Result<CertifiedActionDomain<Self::Action>, String> {
        Ok(CertifiedActionDomain {
            actions: self.actions.clone(),
            certificate: self.certificate.clone(),
        })
    }

    fn apply(
        &self,
        _state: &mut Self::State,
        _context: &mut Self::Context,
        _action: &Self::Action,
    ) -> Result<(), String> {
        Ok(())
    }
}

fn context(value: &ExhaustivenessManifest) -> OracleValidationContext {
    OracleValidationContext::new(value, "state/root", "seed:7/stream:0").expect("context")
}

fn run_root(
    context: OracleValidationContext,
    actions: Vec<u8>,
    certificate: ValidatedCompletionCertificate,
) {
    let adapter = StaticAdapter {
        context,
        actions,
        certificate,
    };
    expand_tree(&adapter, (), (), FiniteTreeDepth::new(0)).expect("valid aggregate root");
}

#[test]
fn multi_operator_finite_tree_requires_and_accepts_exact_registry_coverage() {
    let value = manifest(vec![
        operator("a", vec![finite_dimension("a-choice", 1)]),
        operator("b", vec![finite_dimension("b-choice", 1)]),
    ]);
    let validation_context = context(&value);
    let oracle = CompletionOracle::new();
    let operator_a = oracle
        .certify_finite(
            &validation_context,
            enumerate_finite(
                DomainScope::new("a", "a-choice").expect("scope"),
                1,
                [1_u8],
                |item| {
                    Ok(FiniteOccurrenceDecision::Candidate {
                        fingerprint: vec![*item],
                    })
                },
            )
            .expect("a outcome"),
        )
        .expect("a certificate");
    let operator_b = oracle
        .certify_finite(
            &validation_context,
            enumerate_finite(
                DomainScope::new("b", "b-choice").expect("scope"),
                1,
                [2_u8],
                |item| {
                    Ok(FiniteOccurrenceDecision::Candidate {
                        fingerprint: vec![*item],
                    })
                },
            )
            .expect("b outcome"),
        )
        .expect("b certificate");
    assert!(operator_a.clone().into_disposition().is_none());
    assert!(
        oracle
            .certify_aggregate(
                &validation_context,
                vec![operator_a.clone(), operator_a.clone()],
            )
            .is_err(),
        "two operator-a certificates cannot claim operator-a plus operator-b"
    );
    let constituent_adapter = StaticAdapter {
        context: validation_context.clone(),
        actions: vec![1],
        certificate: operator_a.clone(),
    };
    expand_tree(&constituent_adapter, (), (), FiniteTreeDepth::new(0))
        .expect_err("a constituent cannot enter exhaustive tree expansion");
    let certificate = oracle
        .certify_aggregate(&validation_context, vec![operator_a, operator_b])
        .expect("aggregate finite");
    run_root(validation_context, vec![1, 2], certificate);
}

#[test]
fn sampled_and_hybrid_certificates_remain_non_terminal() {
    let sampled_manifest = manifest(vec![operator("a", vec![sampled_dimension("sample")])]);
    let sampled_context = context(&sampled_manifest);
    let sampled_outcome = enumerate_stratified(
        DomainScope::new("a", "sample").expect("scope"),
        vec![SamplingStratum {
            identity: "low".to_owned(),
            requested_count: 1,
        }],
        [("low".to_owned(), 1_u8)],
        |item| vec![*item],
    )
    .expect("sample");
    let oracle = CompletionOracle::new();
    let sampled_constituent = oracle
        .certify_sampled(
            &sampled_context,
            sampled_outcome,
            "eligible/v1",
            "seed:7/stream:0",
        )
        .expect("sample certificate");
    oracle
        .certify_aggregate(&sampled_context, vec![sampled_constituent.clone()])
        .expect_err("sampled coverage must not become an exhaustive aggregate");
    assert!(sampled_constituent.into_disposition().is_none());

    let hybrid_manifest = manifest(vec![operator(
        "a",
        vec![finite_dimension("finite", 1), sampled_dimension("sample")],
    )]);
    let hybrid_context = context(&hybrid_manifest);
    let hybrid_oracle = CompletionOracle::new();
    let finite = hybrid_oracle
        .certify_finite(
            &hybrid_context,
            enumerate_finite(
                DomainScope::new("a", "finite").expect("scope"),
                1,
                [1_u8],
                |item| {
                    Ok(FiniteOccurrenceDecision::Candidate {
                        fingerprint: vec![*item],
                    })
                },
            )
            .expect("finite"),
        )
        .expect("finite certificate");
    let hybrid_sampled = hybrid_oracle
        .certify_sampled(
            &hybrid_context,
            enumerate_stratified(
                DomainScope::new("a", "sample").expect("scope"),
                vec![SamplingStratum {
                    identity: "low".to_owned(),
                    requested_count: 1,
                }],
                [("low".to_owned(), 2_u8)],
                |item| vec![*item],
            )
            .expect("sample"),
            "eligible/v1",
            "seed:7/stream:0",
        )
        .expect("sample certificate");
    let hybrid = hybrid_oracle
        .certify_hybrid(&hybrid_context, vec![finite], hybrid_sampled)
        .expect("hybrid");
    assert!(hybrid.into_disposition().is_none());
}

#[test]
fn sampled_constituents_remain_scoped_and_non_terminal() {
    let value = manifest(vec![operator(
        "a",
        vec![sampled_dimension("first"), sampled_dimension("second")],
    )]);
    let validation_context = context(&value);
    let oracle = CompletionOracle::new();
    let mut constituents = Vec::new();
    for (dimension, sample) in [("first", 1_u8), ("second", 2_u8)] {
        let outcome = enumerate_stratified(
            DomainScope::new("a", dimension).expect("scope"),
            vec![SamplingStratum {
                identity: "low".to_owned(),
                requested_count: 1,
            }],
            [("low".to_owned(), sample)],
            |item| vec![*item],
        )
        .expect("scoped sample");
        constituents.push(
            oracle
                .certify_sampled(
                    &validation_context,
                    outcome,
                    format!("eligible/{dimension}"),
                    "seed:7/stream:0",
                )
                .expect("scoped sampled certificate"),
        );
    }
    let mut reversed = constituents.clone();
    reversed.reverse();
    oracle
        .certify_non_exhaustive_coverage(&validation_context, Vec::new(), reversed)
        .expect_err("sampled constituents must follow manifest order");
    let coverage = oracle
        .certify_non_exhaustive_coverage(&validation_context, Vec::new(), constituents)
        .expect("sampled-only coverage");
    let CompletionCertificate::Hybrid(certificate) = coverage.evidence() else {
        panic!("expected non-exhaustive coverage");
    };
    assert_eq!(certificate.sampled_certificate_digests.len(), 2);
    assert_eq!(certificate.sampled_action_count, 2);
    assert!(
        certificate
            .projection_claims
            .iter()
            .all(|claim| claim.kind == AggregateConstituentKind::Sampled)
    );
    let serialized_coverage =
        serde_json::to_value(coverage.evidence()).expect("serialize coverage");
    let serialized_hybrid = serialized_coverage
        .get("Hybrid")
        .expect("hybrid serialization envelope");
    assert_eq!(
        serialized_hybrid
            .get("sampled_certificate_digests")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(2)
    );
    assert!(
        serialized_hybrid
            .get("sampled_certificate_digest")
            .is_none()
    );
    assert!(coverage.into_disposition().is_none());
}

#[test]
fn symbolic_infeasibility_enters_tree_as_zero_action_terminal() {
    let value = manifest(vec![operator("a", vec![symbolic_dimension("symbolic")])]);
    let validation_context = context(&value);
    let model = CpModel::new("infeasible")
        .with_variable(CpVariable::new("x", vec![0, 1]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: "x".into(),
            value: 0,
        })
        .with_constraint(CpConstraint::EqualsConstant {
            variable: "x".into(),
            value: 1,
        });
    let request = SymbolicCpRequest::new(
        &value,
        &validation_context,
        DomainScope::new("a", "symbolic").expect("scope"),
        model,
        vec![SymbolicValueBinding::new("x", "x", [("0", 0), ("1", 1)])],
        SymbolicRequestRole::ExhaustiveTree,
        vec!["x".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("replay/v1").expect("replay"),
    )
    .validate()
    .expect("request");
    let evidence =
        RawSymbolicProofEvidence::exhausted(&request, "backend/v1", "checker/v1", Vec::new())
            .expect("evidence");
    let checked = ExhaustiveSymbolicProofChecker::new(Projection)
        .check(&request, &evidence)
        .expect("checked infeasibility");
    let symbolic_constituent = CompletionOracle::new()
        .certify_checked_symbolic(&validation_context, checked)
        .expect("infeasibility");
    let certificate = CompletionOracle::new()
        .certify_aggregate(&validation_context, vec![symbolic_constituent])
        .expect("aggregate");
    let adapter = StaticAdapter {
        context: validation_context,
        actions: Vec::new(),
        certificate,
    };
    let report =
        expand_tree(&adapter, (), (), FiniteTreeDepth::new(1)).expect("terminal symbolic root");
    assert_eq!(report.terminal_node_count(), 1);
}
