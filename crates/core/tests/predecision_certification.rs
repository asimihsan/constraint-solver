// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Certification-boundary tests for predecision domains.

#![expect(
    clippy::expect_used,
    reason = "small deterministic certification fixtures"
)]

use constraint_solver_core::{
    CpAssignment, CpModel, CpObjectiveTerm, CpVariable, DestroyOperatorKind, DomainClassification,
    DomainDimensionManifest, DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
    ExhaustiveSymbolicProofChecker, ExhaustivenessManifest, FeatureKey, FiniteEnumeratedDimension,
    FiniteOccurrenceDecision, FiniteSymbolicDimension, LnsDecisionExecutionContext,
    LnsOperatorAction, LnsOperatorId, LnsStepDecisionIdentity, OperatorExhaustivenessManifest,
    OperatorRegistry, OracleValidationContext, PredecisionConfigurationEntry,
    PredecisionConfigurationSelection, PredecisionCoverageClass, PredecisionDomainDisposition,
    PredecisionFactoredDomain, PredecisionFactoredVariable, PredecisionOperatorDomain,
    PredecisionOperatorEntry, PredecisionProposalCandidate, PredecisionProposalPool,
    PredecisionSearchConfigurationDomain, PredecisionStateRef, RawSymbolicAssignment,
    RawSymbolicProofEvidence, SearchStateVisitId, SearchStateVisitIdentity, SymbolicBlockingPolicy,
    SymbolicCpRequest, SymbolicProjectionDecision, SymbolicProjectionEvaluator,
    SymbolicReplayPolicy, SymbolicRequestRole, SymbolicValueBinding, SymbolicVariableDomain,
    ValidatedCompletionCertificate, enumerate_finite, enumerate_stratified,
};

fn coordinate(run_id: &str) -> LnsStepDecisionIdentity {
    LnsStepDecisionIdentity {
        run_id: run_id.into(),
        outer_iteration: 7,
        execution: LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
    }
}

fn state(payload: &[u8], run_id: &str) -> PredecisionStateRef {
    PredecisionStateRef::from_canonical_bytes(
        payload,
        "policy:canonical",
        "domain:prechoice",
        SearchStateVisitIdentity {
            run_id: run_id.into(),
            ordinal: SearchStateVisitId(3),
        },
        coordinate(run_id),
    )
    .expect("state fixture")
}

fn finite_manifest(dimension: &str) -> ExhaustivenessManifest {
    let operator_id = LnsOperatorId::from("operator:a");
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "schema:v1".into(),
        operator_registry_identity: "registry:v1".into(),
        model_state_identity: "state:v1".into(),
        configuration_identity: "config:v1".into(),
        work_policy_identity: "work:v1".into(),
        generator_identity: "generator:v1".into(),
        ordering_identity: "ordering:v1".into(),
        deduplication_identity: "dedup:v1".into(),
        proof_checker_identity: "checker:v1".into(),
        sampling_policy_identity: "sampling:v1".into(),
        registry: OperatorRegistry {
            operator_ids: vec![operator_id.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id,
            dimensions: vec![DomainDimensionManifest {
                dimension_id: dimension.into(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality: 2,
                    value_source_identity: "source:v1".into(),
                }),
            }],
        }],
    }
}
fn hybrid_manifest() -> ExhaustivenessManifest {
    let mut manifest = finite_manifest("finite");
    manifest.operators[0]
        .dimensions
        .push(DomainDimensionManifest {
            dimension_id: "sampled".into(),
            classification: DomainClassification::Unbounded {
                reason: "unbounded".into(),
                stratification: constraint_solver_core::StratificationPolicy {
                    policy_identity: "strata:v1".into(),
                    strata: vec![constraint_solver_core::SamplingStratum {
                        identity: "low".into(),
                        requested_count: 1,
                    }],
                },
            },
        });
    manifest
}
fn context(
    manifest: &ExhaustivenessManifest,
    state: &PredecisionStateRef,
) -> OracleValidationContext {
    OracleValidationContext::for_predecision(manifest, state, "deterministic:v1")
        .expect("predecision context")
}
fn scope(dimension: &str) -> DomainScope {
    DomainScope::new("operator:a", dimension).expect("scope")
}

fn finite_certificate<T: serde::Serialize>(
    context: &OracleValidationContext,
    dimension: &str,
    rows: &[T],
) -> ValidatedCompletionCertificate {
    let cardinality = u64::try_from(rows.len()).expect("fixture cardinality fits u64");
    let outcome = enumerate_finite(scope(dimension), cardinality, rows, |row| {
        Ok(FiniteOccurrenceDecision::Candidate {
            fingerprint: serde_json::to_vec(row).expect("typed row JSON"),
        })
    })
    .expect("finite outcome");
    constraint_solver_core::CompletionOracle::new()
        .certify_finite(context, outcome)
        .expect("finite certificate")
}

fn action(id: &str) -> LnsOperatorAction {
    LnsOperatorAction::new(id, DestroyOperatorKind::domain(format!("family:{id}")))
}
#[test]
fn exact_rows_bind_typed_json_bytes_and_reject_state_row_mask_and_scope_substitution() {
    let state_a = state(b"state:a", "run:a");
    let state_b = state(b"state:b", "run:b");
    let manifest = finite_manifest("configuration");
    let context_a = context(&manifest, &state_a);
    let rows = vec![
        PredecisionConfigurationEntry::eligible(0, "config:a"),
        PredecisionConfigurationEntry::eligible(1, "config:b"),
    ];
    let certificate = finite_certificate(&context_a, "configuration", &rows);
    let oracle = constraint_solver_core::CompletionOracle::new();
    let domain = PredecisionSearchConfigurationDomain::certify_and_seal(
        &oracle,
        &context_a,
        certificate.clone(),
        state_a.clone(),
        "configuration-order:v1",
        rows.clone(),
    )
    .expect("exact typed configuration rows");
    assert!(matches!(
        domain.disposition,
        PredecisionDomainDisposition::Certified { .. }
    ));
    let authority = constraint_solver_core::PredecisionRunStartAuthority {
        state: state_a.clone(),
        configurations: domain,
    };
    PredecisionConfigurationSelection::new(&authority, "config:a")
        .expect("certified configuration is selectable");

    let mut reordered = rows.clone();
    reordered.swap(0, 1);
    reordered[0].canonical_ordinal = 0;
    reordered[1].canonical_ordinal = 1;
    PredecisionSearchConfigurationDomain::certify_and_seal(
        &oracle,
        &context_a,
        certificate.clone(),
        state_a.clone(),
        "configuration-order:v1",
        reordered,
    )
    .expect_err("row reordering must fail certification");

    let mut mask_substitution = rows.clone();
    mask_substitution[1].eligibility =
        constraint_solver_core::PredecisionConfigurationEligibility::Ineligible {
            reason: "temporarily-disabled".into(),
        };
    PredecisionSearchConfigurationDomain::certify_and_seal(
        &oracle,
        &context_a,
        certificate.clone(),
        state_a.clone(),
        "configuration-order:v1",
        mask_substitution,
    )
    .expect_err("eligibility-mask substitution must fail certification");

    PredecisionSearchConfigurationDomain::certify_and_seal(
        &oracle,
        &context_a,
        certificate.clone(),
        state_b,
        "configuration-order:v1",
        rows.clone(),
    )
    .expect_err("state substitution must fail certification");

    let other_manifest = finite_manifest("other");
    let other_context = context(&other_manifest, &state_a);
    PredecisionSearchConfigurationDomain::certify_and_seal(
        &oracle,
        &other_context,
        certificate,
        state_a,
        "configuration-order:v1",
        rows,
    )
    .expect_err("scope substitution must fail certification");
}
#[test]
fn operator_and_proposal_exact_rows_reject_content_substitution() {
    let state_value = state(b"state:operator", "run:operator");
    let manifest = finite_manifest("actions");
    let context_value = context(&manifest, &state_value);
    let oracle = constraint_solver_core::CompletionOracle::new();
    let entries = vec![
        PredecisionOperatorEntry::eligible(0, action("operator:a")),
        PredecisionOperatorEntry::ineligible(
            1,
            action("operator:a-2"),
            constraint_solver_core::PredecisionOperatorIneligibilityReason::PreconditionsUnsatisfied,
        ),
    ];
    let operator_certificate = finite_certificate(&context_value, "actions", &entries);
    PredecisionOperatorDomain::certify_and_seal(
        &oracle,
        &context_value,
        operator_certificate.clone(),
        state_value.clone(),
        "action-order:v1",
        entries.clone(),
    )
    .expect("operator rows use exact serde JSON fingerprints");
    let mut changed_entries = entries;
    changed_entries[0].action = action("operator:changed");
    PredecisionOperatorDomain::certify_and_seal(
        &oracle,
        &context_value,
        operator_certificate,
        state_value.clone(),
        "action-order:v1",
        changed_entries,
    )
    .expect_err("operator content substitution must fail certification");

    let candidates = vec![
        PredecisionProposalCandidate {
            canonical_ordinal: 0,
            candidate_id: "candidate:a".into(),
            assignment_fingerprint: "assignment:a".into(),
            repair_pool_rank: 0,
        },
        PredecisionProposalCandidate {
            canonical_ordinal: 1,
            candidate_id: "candidate:b".into(),
            assignment_fingerprint: "assignment:b".into(),
            repair_pool_rank: 1,
        },
    ];
    let proposal_certificate = finite_certificate(&context_value, "actions", &candidates);
    PredecisionProposalPool::certify_and_seal(
        &oracle,
        &context_value,
        proposal_certificate.clone(),
        state_value.clone(),
        candidates.clone(),
    )
    .expect("proposal rows use exact serde JSON fingerprints");
    let mut changed_candidates = candidates;
    changed_candidates[1].assignment_fingerprint = "assignment:changed".into();
    PredecisionProposalPool::certify_and_seal(
        &oracle,
        &context_value,
        proposal_certificate,
        state_value,
        changed_candidates,
    )
    .expect_err("proposal content substitution must fail certification");
}

#[test]
fn factored_aggregate_and_hybrid_certificates_do_not_expand_cartesian_rows() {
    let state_value = state(b"state:aggregate", "run:aggregate");
    let manifest = finite_manifest("factored");
    let context_value = context(&manifest, &state_value);
    let oracle = constraint_solver_core::CompletionOracle::new();
    let aggregate_finite = finite_certificate(&context_value, "factored", &["x=0", "x=1"]);
    let aggregate = oracle
        .certify_aggregate(&context_value, vec![aggregate_finite])
        .expect("aggregate finite certificate");
    let aggregate_classification = manifest.validate().expect("classification");
    let aggregate_domain = PredecisionFactoredDomain::certify_and_seal(
        &oracle,
        &context_value,
        aggregate.clone(),
        state_value.clone(),
        action("operator:a"),
        manifest.clone(),
        aggregate_classification.clone(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .expect("factored aggregate proof");
    assert_eq!(aggregate_domain.retained_action_count, 2);
    let PredecisionDomainDisposition::Certified {
        coverage: aggregate_coverage,
    } = aggregate_domain.disposition
    else {
        panic!("factored domain must be certified")
    };
    assert_eq!(
        aggregate_coverage.class(),
        PredecisionCoverageClass::Aggregate
    );
    assert_eq!(aggregate_coverage.action_count(), 2);
    PredecisionFactoredDomain::certify_and_seal(
        &oracle,
        &context_value,
        aggregate,
        state_value,
        action("operator:a"),
        manifest,
        aggregate_classification,
        vec![PredecisionFactoredVariable {
            dimension_id: "factored".into(),
            variable_id: "unauthenticated".into(),
            values: vec!["x".into()],
        }],
        Vec::new(),
        Vec::new(),
    )
    .expect_err("aggregate proof must reject unauthenticated variable metadata");
    let state_hybrid = state(b"state:hybrid", "run:hybrid");
    let hybrid_manifest_value = hybrid_manifest();
    let hybrid_context = context(&hybrid_manifest_value, &state_hybrid);
    let hybrid_finite = finite_certificate(&hybrid_context, "finite", &["finite:0", "finite:1"]);
    let sampled = oracle
        .certify_sampled(
            &hybrid_context,
            enumerate_stratified(
                scope("sampled"),
                vec![constraint_solver_core::SamplingStratum {
                    identity: "low".into(),
                    requested_count: 1,
                }],
                [("low".into(), "sample:0".to_owned())],
                |value| value.as_bytes().to_vec(),
            )
            .expect("sampled outcome"),
            "population:v1",
            "seed:v1",
        )
        .expect("sampled certificate");
    let hybrid = oracle
        .certify_hybrid(&hybrid_context, vec![hybrid_finite], sampled)
        .expect("hybrid certificate");
    let hybrid_classification = hybrid_manifest_value.validate().expect("classification");
    let hybrid_domain = PredecisionFactoredDomain::certify_and_seal(
        &oracle,
        &hybrid_context,
        hybrid,
        state_hybrid,
        action("operator:a"),
        hybrid_manifest_value,
        hybrid_classification,
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .expect("hybrid factored proof");
    let PredecisionDomainDisposition::Certified {
        coverage: hybrid_coverage,
    } = hybrid_domain.disposition
    else {
        panic!("hybrid domain must be certified")
    };
    assert_eq!(hybrid_coverage.class(), PredecisionCoverageClass::Hybrid);
    assert_eq!(hybrid_coverage.action_count(), 3);
}
#[derive(Clone, Copy)]
struct ProjectX;

impl SymbolicProjectionEvaluator for ProjectX {
    fn identity(&self) -> &str {
        "dedup:v1"
    }

    fn evaluate(
        &self,
        projection: &constraint_solver_core::SymbolicOrderedProjection,
    ) -> SymbolicProjectionDecision {
        SymbolicProjectionDecision::Candidate {
            fingerprint: projection
                .value("x")
                .expect("x projection")
                .as_bytes()
                .to_vec(),
        }
    }
}

#[test]
fn symbolic_value_only_proof_has_zero_action_coverage() {
    let state_value = state(b"state:symbolic", "run:symbolic");
    let mut manifest = finite_manifest("symbolic");
    manifest.operators[0].dimensions[0].classification =
        DomainClassification::FiniteSymbolic(FiniteSymbolicDimension {
            variables: vec![SymbolicVariableDomain {
                variable_id: "x".into(),
                values: vec!["zero".into(), "one".into()],
            }],
            proof_system_identity: "cp:v1".into(),
            objective: Some(constraint_solver_core::SymbolicObjectivePolicy {
                objective_identity: "minimize-x:v1".into(),
                tie_policy: constraint_solver_core::SymbolicTiePolicy::CanonicalRepresentative,
            }),
            domain_size_bound: 2,
        });
    let context_value = context(&manifest, &state_value);
    let model = CpModel::new("symbolic-model")
        .with_variable(CpVariable::new("x", vec![0, 1]))
        .with_objective_term(CpObjectiveTerm::MinimizeAbs {
            variable: "x".into(),
            target: 0,
            weight: 1,
            feature: FeatureKey::from("distance"),
        });
    let request = SymbolicCpRequest::new(
        &manifest,
        &context_value,
        scope("symbolic"),
        model.clone(),
        vec![SymbolicValueBinding::new(
            "x",
            "x",
            [("zero", 0), ("one", 1)],
        )],
        SymbolicRequestRole::ValueOracle,
        vec!["x".into()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("replay:v1").expect("replay"),
    )
    .validate()
    .expect("symbolic request");
    let assignments = [0_i64, 1]
        .into_iter()
        .map(|value| {
            let mut assignment = CpAssignment::default();
            assignment.insert("x".into(), value);
            RawSymbolicAssignment {
                score: model
                    .score_assignment(&assignment)
                    .expect("score")
                    .evaluated(constraint_solver_core::EvaluationStatus::ModelFeasible),
                assignment,
            }
        })
        .collect();
    let evidence = RawSymbolicProofEvidence::exhausted(
        &request,
        "backend:v1",
        request.checker_identity(),
        assignments,
    )
    .expect("evidence");
    let checked = ExhaustiveSymbolicProofChecker::new(ProjectX)
        .check(&request, &evidence)
        .expect("checked value proof");
    let certificate = constraint_solver_core::CompletionOracle::new()
        .certify_checked_symbolic(&context_value, checked)
        .expect("value certificate");
    let classification = manifest.validate().expect("classification");
    let domain = PredecisionFactoredDomain::certify_and_seal(
        &constraint_solver_core::CompletionOracle::new(),
        &context_value,
        certificate,
        state_value,
        action("operator:a"),
        manifest,
        classification,
        vec![PredecisionFactoredVariable {
            dimension_id: "symbolic".into(),
            variable_id: "x".into(),
            values: vec!["zero".into(), "one".into()],
        }],
        Vec::new(),
        Vec::new(),
    )
    .expect("value-only factored domain");
    assert_eq!(domain.retained_action_count, 0);
    let PredecisionDomainDisposition::Certified { coverage } = domain.disposition else {
        panic!("value-only domain must be certified")
    };
    assert_eq!(
        coverage.class(),
        PredecisionCoverageClass::SymbolicValueOnly
    );
    assert_eq!(coverage.action_count(), 0);
}
