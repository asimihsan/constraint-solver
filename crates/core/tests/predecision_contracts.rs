// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Adversarial tests for the opaque predecision contracts.

#![expect(clippy::expect_used, reason = "contract fixtures fail loudly")]

use constraint_solver_core::{
    CompletionOracle, DestroyOperatorKind, DomainClassification, DomainDimensionManifest,
    DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, ExhaustivenessManifest,
    FiniteEnumeratedDimension, FiniteOccurrenceDecision, LnsDecisionExecutionContext,
    LnsOperatorAction, LnsOperatorId, LnsStepDecisionIdentity, OperatorExhaustivenessManifest,
    OperatorRegistry, OracleValidationContext, PredecisionConfigurationEntry,
    PredecisionDomainDisposition, PredecisionFactoredDomain, PredecisionFactoredParameter,
    PredecisionFactoredVariable, PredecisionFactoredVariableRef, PredecisionHardConstraint,
    PredecisionOperatorDomain, PredecisionOperatorEntry, PredecisionProposalCandidate,
    PredecisionProposalPool, PredecisionRunStartAuthority, PredecisionSearchConfigurationDomain,
    PredecisionStateRef, PredecisionStateRefValidationError, PredecisionUnsupportedReason,
    SearchStateVisitId, SearchStateVisitIdentity, enumerate_finite,
};

fn coordinate() -> LnsStepDecisionIdentity {
    LnsStepDecisionIdentity {
        run_id: "run:predecision".into(),
        outer_iteration: 7,
        execution: LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
    }
}

fn state_ref() -> PredecisionStateRef {
    PredecisionStateRef::from_canonical_bytes(
        b"canonical-state:v1",
        "policy:canonical",
        "domain:prechoice",
        SearchStateVisitIdentity {
            run_id: "run:predecision".into(),
            ordinal: SearchStateVisitId(3),
        },
        coordinate(),
    )
    .expect("fixture state reference should validate")
}

const fn unsupported() -> PredecisionDomainDisposition {
    PredecisionDomainDisposition::Unsupported {
        reason: PredecisionUnsupportedReason::CapabilityUnavailable,
    }
}

#[test]
fn state_reference_contains_no_selected_configuration() {
    let reference = state_ref();
    assert_eq!(reference.policy_id(), "policy:canonical");
    assert_eq!(reference.prechoice_domain_id(), "domain:prechoice");
    let bytes = serde_json::to_vec(&reference).expect("state reference should serialize");
    let text = String::from_utf8(bytes).expect("JSON should be UTF-8");
    assert!(!text.contains("effective_config_id"));
    assert!(!text.contains("config:canonical"));
}

#[test]
fn state_reference_rejects_zero_payload_digest() {
    let error = PredecisionStateRef::from_canonical_bytes(
        b"canonical-state:v1",
        "",
        "domain:prechoice",
        SearchStateVisitIdentity {
            run_id: "run:predecision".into(),
            ordinal: SearchStateVisitId(3),
        },
        coordinate(),
    )
    .expect_err("zero digest must fail closed");
    assert_eq!(
        error,
        PredecisionStateRefValidationError::EmptyIdentity { field: "policy_id" }
    );
}

#[test]
fn selected_only_configuration_cannot_become_run_start_authority() {
    let state = state_ref();
    let configurations = PredecisionSearchConfigurationDomain::seal(
        state.clone(),
        "configuration-order:v1",
        Vec::new(),
        PredecisionDomainDisposition::Empty {
            reason: "no provider".into(),
        },
    )
    .expect("empty domain should seal");
    let authority = PredecisionRunStartAuthority {
        state,
        configurations,
    };
    authority
        .validate()
        .expect_err("empty configuration authority is unauthenticated");
}

#[test]
fn certified_zero_cardinality_configuration_domain_is_authoritative() {
    let state = state_ref();
    let mut manifest = panic_manifest();
    let DomainClassification::FiniteEnumerated(dimension) =
        &mut manifest.operators[0].dimensions[0].classification
    else {
        panic!("fixture must remain finite enumerated")
    };
    dimension.cardinality = 0;
    let context = OracleValidationContext::for_predecision(&manifest, &state, "deterministic:v1")
        .expect("zero-cardinality context");
    let rows: Vec<PredecisionConfigurationEntry> = Vec::new();
    let outcome = enumerate_finite(
        DomainScope::new("operator:a", "choice").expect("scope"),
        0,
        &rows,
        |row| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: serde_json::to_vec(row).expect("row JSON"),
            })
        },
    )
    .expect("zero-cardinality enumeration");
    let oracle = CompletionOracle::new();
    let certificate = oracle
        .certify_finite(&context, outcome)
        .expect("zero-cardinality certificate");
    let configurations = PredecisionSearchConfigurationDomain::certify_and_seal(
        &oracle,
        &context,
        certificate,
        state.clone(),
        "configuration-order:v1",
        rows,
    )
    .expect("certified empty domain");
    PredecisionRunStartAuthority {
        state,
        configurations,
    }
    .validate()
    .expect("certified zero-cardinality coverage is authoritative");
}

#[test]
fn factored_domain_rejects_unknown_constraint_incidence() {
    let action = LnsOperatorAction::new("operator:a", DestroyOperatorKind::domain("family:a"));
    let manifest = panic_manifest();
    let classification = manifest.validate().expect("manifest fixture");
    let result = PredecisionFactoredDomain::seal(
        state_ref(),
        action,
        manifest,
        classification,
        vec![PredecisionFactoredVariable {
            dimension_id: "choice".into(),
            variable_id: "x".into(),
            values: vec!["0".into(), "1".into()],
        }],
        vec![PredecisionFactoredParameter {
            parameter_id: "p".into(),
            canonical_value: "v".into(),
        }],
        vec![PredecisionHardConstraint {
            constraint_id: "c".into(),
            variables: vec![PredecisionFactoredVariableRef {
                dimension_id: "choice".into(),
                variable_id: "missing".into(),
            }],
        }],
        unsupported(),
        0,
    );
    result.expect_err("unknown variable incidence must fail closed");
}

#[test]
fn factored_domain_accepts_current_schema_and_rejects_previous_schema() {
    let mut action = LnsOperatorAction::new("operator:a", DestroyOperatorKind::domain("family:a"));
    action.repair_operator_id = "repair:a".into();
    action.repair_config_id = "repair-config:a".into();
    let manifest = panic_manifest();
    let classification = manifest.validate().expect("manifest fixture");
    let domain = PredecisionFactoredDomain::seal(
        state_ref(),
        action,
        manifest,
        classification,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        unsupported(),
        0,
    )
    .expect("unsupported factored domain should seal");
    let encoded = serde_json::to_value(&domain).expect("current domain should serialize");
    let decoded: PredecisionFactoredDomain =
        serde_json::from_value(encoded.clone()).expect("current domain should deserialize");
    assert_eq!(decoded, domain);

    let mut stale = encoded;
    stale["schema_version"] = serde_json::json!(2_u32);
    let _error = serde_json::from_value::<PredecisionFactoredDomain>(stale)
        .expect_err("previous domain schema must be rejected");

    let mut retired_budget =
        serde_json::to_value(&domain).expect("current domain should serialize");
    retired_budget["selected_action"]["repair_budget"] =
        serde_json::json!({"SearchCycleLimit": 7_u64});
    serde_json::from_value::<PredecisionFactoredDomain>(retired_budget)
        .expect_err("current domain must reject retired scalar budget");
}

#[test]
fn proposal_pool_rejects_duplicate_assignment_fingerprints() {
    let candidate = |id: &str| PredecisionProposalCandidate {
        canonical_ordinal: u64::from(id != "a"),
        candidate_id: id.into(),
        assignment_fingerprint: "assignment:same".into(),
        repair_pool_rank: u64::from(id != "a"),
    };
    let result = PredecisionProposalPool::seal(
        state_ref(),
        vec![candidate("a"), candidate("b")],
        unsupported(),
    );
    result.expect_err("duplicate assignment fingerprints must fail closed");
}

#[test]
fn truncation_requires_positive_omission_accounting() {
    let state = state_ref();
    let action = LnsOperatorAction::new("operator:a", DestroyOperatorKind::domain("family:a"));
    let entry = constraint_solver_core::PredecisionOperatorEntry::eligible(0, action);
    let error = PredecisionOperatorDomain::seal(
        state,
        "order:v1",
        vec![entry],
        PredecisionDomainDisposition::Truncated {
            declared_bound: 1,
            retained_count: 1,
            omitted_count: 0,
        },
    )
    .expect_err("zero omitted count cannot claim truncation");
    assert!(error.to_string().contains("count accounting"));
}

#[test]
fn operator_domain_allows_same_family_different_typed_actions() {
    let mut first = LnsOperatorAction::new(
        "operator:first",
        DestroyOperatorKind::domain("family:shared"),
    );
    first.repair_config_id = "repair-config:first".into();
    let mut second = LnsOperatorAction::new(
        "operator:second",
        DestroyOperatorKind::domain("family:shared"),
    );
    second.repair_config_id = "repair-config:second".into();
    let domain = PredecisionOperatorDomain::seal(
        state_ref(),
        "order:v1",
        vec![
            PredecisionOperatorEntry::eligible(0, first),
            PredecisionOperatorEntry::eligible(1, second),
        ],
        PredecisionDomainDisposition::Truncated {
            declared_bound: 3,
            retained_count: 2,
            omitted_count: 1,
        },
    )
    .expect("same-family actions with distinct typed identities are valid");
    assert_eq!(domain.entries().len(), 2);
}

#[test]
fn operator_domain_rejects_duplicate_operator_identity() {
    let action = LnsOperatorAction::new(
        "operator:duplicate",
        DestroyOperatorKind::domain("family:shared"),
    );
    let error = PredecisionOperatorDomain::seal(
        state_ref(),
        "order:v1",
        vec![
            PredecisionOperatorEntry::eligible(0, action.clone()),
            PredecisionOperatorEntry::eligible(1, action),
        ],
        unsupported(),
    )
    .expect_err("one operator identity cannot name two domain members");
    assert_eq!(
        error,
        constraint_solver_core::PredecisionDomainValidationError::DuplicateMember
    );
}

#[test]
fn run_start_rejects_non_exhaustive_configuration_coverage() {
    let state = state_ref();
    let configurations = PredecisionSearchConfigurationDomain::seal(
        state.clone(),
        "configuration-order:v1",
        vec![PredecisionConfigurationEntry::eligible(0, "config:a")],
        PredecisionDomainDisposition::Truncated {
            declared_bound: 2,
            retained_count: 1,
            omitted_count: 1,
        },
    )
    .expect("truncated domain accounting should be internally valid");
    let authority = PredecisionRunStartAuthority {
        state,
        configurations,
    };
    authority
        .validate()
        .expect_err("run-start must reject retained rows with omitted configurations");
}

#[test]
fn proposal_pool_binds_capacity_admission_mask_and_overflow_accounting() {
    let candidate = |id: &str| PredecisionProposalCandidate {
        canonical_ordinal: u64::from(id != "a"),
        candidate_id: id.into(),
        assignment_fingerprint: format!("assignment:{id}").into(),
        repair_pool_rank: u64::from(id != "a"),
    };
    let candidates = vec![candidate("a"), candidate("b")];
    let mask = vec![
        constraint_solver_core::PredecisionProposalEligibility::Admitted,
        constraint_solver_core::PredecisionProposalEligibility::Rejected {
            reason: constraint_solver_core::PredecisionProposalRejectionReason::AdmissionPolicy,
        },
    ];
    let pool = PredecisionProposalPool::seal_with_bound(
        state_ref(),
        2,
        candidates.clone(),
        mask.clone(),
        PredecisionDomainDisposition::Truncated {
            declared_bound: 2,
            retained_count: 2,
            omitted_count: 3,
        },
    )
    .expect("capacity-full truncation may omit more rows than the capacity");
    assert_eq!(pool.accounting.omitted_count, 3);

    let mut changed_mask = pool.clone();
    changed_mask.eligibility_mask[0] =
        constraint_solver_core::PredecisionProposalEligibility::Rejected {
            reason: constraint_solver_core::PredecisionProposalRejectionReason::AdmissionPolicy,
        };
    changed_mask
        .validate()
        .expect_err("mask mutation must break the sealed commitment");

    let mut changed_bound = pool;
    changed_bound.accounting.declared_bound = 3;
    changed_bound
        .validate()
        .expect_err("bound mutation must break accounting and the commitment");

    let invalid = PredecisionProposalPool::seal_with_bound(
        state_ref(),
        3,
        candidates,
        mask,
        PredecisionDomainDisposition::Truncated {
            declared_bound: 3,
            retained_count: 2,
            omitted_count: 1,
        },
    );
    invalid.expect_err("below-capacity rows cannot claim capacity truncation");
}

fn panic_manifest() -> ExhaustivenessManifest {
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
                dimension_id: "choice".into(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality: 1,
                    value_source_identity: "source:v1".into(),
                }),
            }],
        }],
    }
}
