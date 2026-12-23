// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Provider request and response authority tests.

#![expect(clippy::expect_used, reason = "contract fixtures fail loudly")]

use constraint_solver_core::{
    CompletionOracle, DestroyOperatorKind, DomainClassification, DomainDimensionManifest,
    DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, EvaluatedScore, EvaluationStatus,
    ExhaustivenessManifest, FiniteEnumeratedDimension, FiniteOccurrenceDecision,
    LnsDecisionExecutionContext, LnsOperatorAction, LnsOperatorId, LnsStepDecisionIdentity,
    MultiLevelScore, Neighborhood, OperatorExhaustivenessManifest, OperatorRegistry,
    PredecisionConfigurationEntry, PredecisionDomainDisposition, PredecisionFactoredDomain,
    PredecisionNeighborhoodDomainProvider, PredecisionNeighborhoodDomainRequest,
    PredecisionOperatorDomain, PredecisionOperatorDomainProvider, PredecisionOperatorDomainRequest,
    PredecisionOperatorEntry, PredecisionProposalPool, PredecisionProposalPoolProjection,
    PredecisionProposalPoolProvider, PredecisionProposalPoolRequest, PredecisionProviderResult,
    PredecisionRepairDomainProvider, PredecisionRepairDomainRequest, PredecisionRunStartAuthority,
    PredecisionRunStartRequest, PredecisionSearchConfigurationDomain, PredecisionStateProvider,
    PredecisionStateRef, PredecisionStateRequest, PredecisionUnsupportedReason, RepairSubproblem,
    ScoreSchema, SearchStateVisitId, SearchStateVisitIdentity, enumerate_finite,
};

fn coordinate() -> LnsStepDecisionIdentity {
    LnsStepDecisionIdentity {
        run_id: "run:provider".into(),
        outer_iteration: 1,
        execution: LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
    }
}

fn manifest_for(operator_id: &str) -> ExhaustivenessManifest {
    let operator_key = LnsOperatorId::from(operator_id);
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "schema:provider".into(),
        operator_registry_identity: "registry:provider".into(),
        model_state_identity: "state:provider".into(),
        configuration_identity: "config:provider".into(),
        work_policy_identity: "work:provider".into(),
        generator_identity: "generator:provider".into(),
        ordering_identity: "ordering:provider".into(),
        deduplication_identity: "dedup:provider".into(),
        proof_checker_identity: "checker:provider".into(),
        sampling_policy_identity: "sampling:provider".into(),
        registry: OperatorRegistry {
            operator_ids: vec![operator_key.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id: operator_key,
            dimensions: vec![DomainDimensionManifest {
                dimension_id: "choice".into(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality: 1,
                    value_source_identity: "source:provider".into(),
                }),
            }],
        }],
    }
}

fn state(payload: &[u8]) -> PredecisionStateRef {
    PredecisionStateRef::from_canonical_bytes(
        payload,
        "policy:provider",
        "domain:provider",
        SearchStateVisitIdentity {
            run_id: "run:provider".into(),
            ordinal: SearchStateVisitId(1),
        },
        coordinate(),
    )
    .expect("state fixture validates")
}

fn raw_projection(pool: &PredecisionProposalPool) -> PredecisionProposalPoolProjection {
    PredecisionProposalPoolProjection::new(
        pool.state.clone(),
        pool.candidates.clone(),
        pool.accounting.declared_bound,
    )
    .expect("raw projection")
}

fn run_start_authority(state: PredecisionStateRef) -> PredecisionRunStartAuthority {
    let manifest = manifest_for("operator:a");
    let context = constraint_solver_core::OracleValidationContext::for_predecision(
        &manifest,
        &state,
        "deterministic:provider",
    )
    .expect("context");
    let rows = vec![PredecisionConfigurationEntry::eligible(0, "config:a")];
    let outcome = enumerate_finite(
        DomainScope::new("operator:a", "choice").expect("scope"),
        1,
        &rows,
        |row| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: serde_json::to_vec(row).expect("row"),
            })
        },
    )
    .expect("outcome");
    let oracle = CompletionOracle::new();
    let certificate = oracle
        .certify_finite(&context, outcome)
        .expect("certificate");
    let configurations = PredecisionSearchConfigurationDomain::certify_and_seal(
        &oracle,
        &context,
        certificate,
        state.clone(),
        "configuration-order:v1",
        rows,
    )
    .expect("configuration domain");
    PredecisionRunStartAuthority {
        state,
        configurations,
    }
}

struct RunStartProvider {
    response: PredecisionProviderResult<PredecisionRunStartAuthority>,
}

impl PredecisionStateProvider<()> for RunStartProvider {
    fn run_start_authority(
        &self,
        _problem: &(),
        _request: &PredecisionRunStartRequest,
    ) -> PredecisionProviderResult<PredecisionRunStartAuthority> {
        self.response.clone()
    }
}

#[test]
fn foreign_state_run_start_response_is_rejected() {
    let request = PredecisionRunStartRequest::new(state(b"state:request")).expect("request");
    let foreign = run_start_authority(state(b"state:foreign"));
    let provider = RunStartProvider {
        response: PredecisionProviderResult::from_validated(&request, foreign),
    };
    let error = provider
        .query_run_start(&(), &request)
        .expect_err("foreign-state run-start authority must fail closed");
    assert!(matches!(
        error,
        constraint_solver_core::PredecisionProviderRequestError::MalformedResponse
    ));
}

#[test]
fn state_json_validation_is_fail_closed() {
    let value = serde_json::to_value(state(b"state:a")).expect("serialize state");
    let mut object = value.as_object().expect("state object").clone();
    object.insert("schema_version".into(), serde_json::json!(999_u32));
    let error = serde_json::from_value::<PredecisionStateRef>(object.into())
        .expect_err("unknown state schema must be rejected");
    assert!(
        error
            .to_string()
            .contains("unsupported predecision state-ref schema")
    );
}

#[derive(Clone)]
struct FixedProvider {
    response: PredecisionProviderResult<PredecisionOperatorDomain>,
}

impl PredecisionOperatorDomainProvider<()> for FixedProvider {
    fn operator_domain(
        &self,
        _problem: &(),
        _request: &PredecisionOperatorDomainRequest,
    ) -> PredecisionProviderResult<PredecisionOperatorDomain> {
        self.response.clone()
    }
}

#[test]
fn provider_does_not_expose_payload_for_foreign_state_or_coordinate() {
    let state_a = state(b"state:a");
    let state_b = state(b"state:b");
    let request_a =
        PredecisionOperatorDomainRequest::new(state_a.clone(), coordinate(), Vec::new())
            .expect("request a");
    let request_b = PredecisionOperatorDomainRequest::new(state_b, coordinate(), Vec::new())
        .expect("request b");
    let domain = PredecisionOperatorDomain::seal(
        state_a,
        "order:v1",
        Vec::new(),
        PredecisionDomainDisposition::Unsupported {
            reason: constraint_solver_core::PredecisionUnsupportedReason::CapabilityUnavailable,
        },
    )
    .expect("domain fixture");
    let provider = FixedProvider {
        response: PredecisionProviderResult::from_validated(&request_a, domain),
    };
    let error = provider
        .query_operator_domain(&(), &request_b)
        .expect_err("foreign state must fail before payload exposure");
    assert!(matches!(
        error,
        constraint_solver_core::PredecisionProviderRequestError::RequestMismatch
    ));
}

#[test]
fn operator_provider_must_preserve_the_selectors_exact_action_projection() {
    let state = state(b"state:operator-projection");
    let first = LnsOperatorAction::new("operator:a", DestroyOperatorKind::domain("family:a"));
    let second = LnsOperatorAction::new("operator:b", DestroyOperatorKind::domain("family:b"));
    let request = PredecisionOperatorDomainRequest::new(
        state.clone(),
        coordinate(),
        vec![first.clone(), second.clone()],
    )
    .expect("operator projection request");
    let rows = vec![
        PredecisionOperatorEntry::eligible(0, second),
        PredecisionOperatorEntry::eligible(1, first),
    ];
    let mut manifest = manifest_for("operator:a");
    manifest.operators[0].dimensions[0].classification =
        DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
            cardinality: 2,
            value_source_identity: "source:provider".into(),
        });
    let context = constraint_solver_core::OracleValidationContext::for_predecision(
        &manifest,
        &state,
        "deterministic:provider",
    )
    .expect("operator context");
    let outcome = enumerate_finite(
        DomainScope::new("operator:a", "choice").expect("scope"),
        2,
        &rows,
        |row| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: serde_json::to_vec(row).expect("row"),
            })
        },
    )
    .expect("operator enumeration");
    let oracle = CompletionOracle::new();
    let certificate = oracle
        .certify_finite(&context, outcome)
        .expect("operator certificate");
    let reordered = PredecisionOperatorDomain::certify_and_seal(
        &oracle,
        &context,
        certificate,
        state,
        "order:v1",
        rows,
    )
    .expect("well-formed but reordered domain");
    let provider = FixedProvider {
        response: PredecisionProviderResult::from_validated(&request, reordered),
    };
    assert_eq!(
        provider.query_operator_domain(&(), &request),
        Err(constraint_solver_core::PredecisionProviderRequestError::MalformedResponse)
    );
}

#[test]
fn selected_action_request_identity_is_typed() {
    let state = state(b"state:action");
    let action = LnsOperatorAction::new("operator:a", DestroyOperatorKind::domain("family:a"));
    let request = constraint_solver_core::PredecisionNeighborhoodDomainRequest::new(
        state.clone(),
        action,
        coordinate(),
    )
    .expect("neighborhood request");
    let changed = LnsOperatorAction::new("operator:b", DestroyOperatorKind::domain("family:b"));
    let mismatch = constraint_solver_core::PredecisionNeighborhoodDomainRequest::new(
        state,
        changed,
        coordinate(),
    )
    .expect("changed action remains a typed request");
    assert_ne!(request, mismatch);
}

#[derive(Clone)]
struct NeighborhoodProvider {
    response: PredecisionProviderResult<PredecisionFactoredDomain>,
    calls: std::rc::Rc<std::cell::Cell<u32>>,
}

impl PredecisionNeighborhoodDomainProvider<()> for NeighborhoodProvider {
    fn neighborhood_domain(
        &self,
        _problem: &(),
        _request: &PredecisionNeighborhoodDomainRequest,
    ) -> PredecisionProviderResult<PredecisionFactoredDomain> {
        self.calls.set(self.calls.get() + 1);
        self.response.clone()
    }
}

#[test]
fn neighborhood_response_for_action_a_cannot_satisfy_action_b() {
    let state_value = state(b"neighborhood:action");
    let action_a = LnsOperatorAction::new("operator:a", DestroyOperatorKind::domain("family:a"));
    let action_b = LnsOperatorAction::new("operator:b", DestroyOperatorKind::domain("family:b"));
    let request_a = PredecisionNeighborhoodDomainRequest::new(
        state_value.clone(),
        action_a.clone(),
        coordinate(),
    )
    .expect("request a");
    let request_b =
        PredecisionNeighborhoodDomainRequest::new(state_value.clone(), action_b, coordinate())
            .expect("request b");
    let manifest = manifest_for(action_a.operator_id.as_str());
    let classification = manifest.validate().expect("manifest");
    let domain = PredecisionFactoredDomain::seal(
        state_value,
        action_a,
        manifest,
        classification,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        PredecisionDomainDisposition::Unsupported {
            reason: PredecisionUnsupportedReason::CapabilityUnavailable,
        },
        0,
    )
    .expect("factored domain");
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let provider = NeighborhoodProvider {
        response: PredecisionProviderResult::from_validated(&request_a, domain),
        calls: std::rc::Rc::clone(&calls),
    };

    let error = provider
        .query_neighborhood_domain(&(), &request_b)
        .expect_err("action substitution must fail closed");
    assert!(matches!(
        error,
        constraint_solver_core::PredecisionProviderRequestError::RequestMismatch
    ));
    assert_eq!(calls.get(), 1, "valid action B reaches only its callback");
}

#[test]
fn proposal_pool_request_rejects_foreign_state_before_query() {
    let state_a = state(b"pool:a");
    let state_b = state(b"pool:b");
    let pool = PredecisionProposalPool::seal(
        state_a.clone(),
        Vec::new(),
        PredecisionDomainDisposition::Unsupported {
            reason: PredecisionUnsupportedReason::CapabilityUnavailable,
        },
    )
    .expect("empty pool fixture");
    let projection = raw_projection(&pool);
    let _request_a = PredecisionProposalPoolRequest::new(state_a, &projection).expect("request a");
    PredecisionProposalPoolRequest::new(state_b, &projection)
        .expect_err("foreign state must fail before proposal query");
}

#[derive(Clone)]
struct ProposalProvider {
    response: PredecisionProviderResult<PredecisionProposalPool>,
    calls: std::rc::Rc<std::cell::Cell<u32>>,
}

impl PredecisionProposalPoolProvider<()> for ProposalProvider {
    fn proposal_pool(
        &self,
        _problem: &(),
        _request: &PredecisionProposalPoolRequest,
        _projection: &PredecisionProposalPoolProjection,
    ) -> PredecisionProviderResult<PredecisionProposalPool> {
        self.calls.set(self.calls.get() + 1);
        self.response.clone()
    }
}

#[test]
fn proposal_a_response_cannot_be_exposed_for_request_b() {
    let state_a = state(b"proposal:a");
    let state_b = state(b"proposal:b");
    let pool_a = PredecisionProposalPool::seal(
        state_a.clone(),
        Vec::new(),
        PredecisionDomainDisposition::Unsupported {
            reason: PredecisionUnsupportedReason::CapabilityUnavailable,
        },
    )
    .expect("pool a");
    let pool_b = PredecisionProposalPool::seal(
        state_b.clone(),
        Vec::new(),
        PredecisionDomainDisposition::Unsupported {
            reason: PredecisionUnsupportedReason::CapabilityUnavailable,
        },
    )
    .expect("pool b");
    let projection_a = raw_projection(&pool_a);
    let projection_b = raw_projection(&pool_b);
    let request_a = PredecisionProposalPoolRequest::new(state_a, &projection_a).expect("request a");
    let request_b = PredecisionProposalPoolRequest::new(state_b, &projection_b).expect("request b");
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let provider = ProposalProvider {
        response: PredecisionProviderResult::from_validated(&request_a, pool_a),
        calls: std::rc::Rc::clone(&calls),
    };

    let response_error = provider
        .query_proposal_pool(&(), &request_b, &projection_b)
        .expect_err("response bound to proposal A must not satisfy request B");
    assert!(matches!(
        response_error,
        constraint_solver_core::PredecisionProviderRequestError::RequestMismatch
    ));
    assert_eq!(calls.get(), 1, "valid request B reaches only its callback");

    let raw_input_error = provider
        .query_proposal_pool(&(), &request_a, &projection_b)
        .expect_err("raw pool B must not satisfy request A");
    assert!(matches!(
        raw_input_error,
        constraint_solver_core::PredecisionProviderRequestError::InvalidRequest
    ));
    assert_eq!(
        calls.get(),
        1,
        "raw pool substitution is rejected before callback"
    );
}

#[test]
fn raw_repair_inputs_are_checked_before_callback() {
    let state_value = state(b"repair:raw");
    let action = LnsOperatorAction::new("operator:repair", DestroyOperatorKind::domain("family"));
    let neighborhood = Neighborhood::new("neighborhood:a", Vec::new());
    let schema = ScoreSchema::new("provider", 1, ["quality"]).expect("score schema");
    let score = MultiLevelScore::from_values(schema, [0]).expect("score");
    let subproblem = RepairSubproblem::new(
        "subproblem:a",
        Vec::new(),
        EvaluatedScore {
            score,
            status: EvaluationStatus::ModelFeasible,
        },
    );
    let request = PredecisionRepairDomainRequest::new(
        state_value,
        action,
        coordinate(),
        &neighborhood,
        &subproblem,
    )
    .expect("repair request");
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let provider = CountingRepairProvider {
        calls: std::rc::Rc::clone(&calls),
    };
    let foreign_neighborhood = Neighborhood::new("neighborhood:b", Vec::new());

    let error = provider
        .query_repair_domain(&(), &request, &foreign_neighborhood, &subproblem)
        .expect_err("foreign raw neighborhood must fail before callback");
    assert!(matches!(
        error,
        constraint_solver_core::PredecisionProviderRequestError::InvalidRequest
    ));
    assert_eq!(
        calls.get(),
        0,
        "raw substitution is rejected before callback"
    );
}

#[derive(Clone)]
struct CountingRepairProvider {
    calls: std::rc::Rc<std::cell::Cell<u32>>,
}

impl PredecisionRepairDomainProvider<()> for CountingRepairProvider {
    fn repair_domain(
        &self,
        _problem: &(),
        _request: &PredecisionRepairDomainRequest,
        _neighborhood: &Neighborhood,
        _subproblem: &RepairSubproblem,
    ) -> PredecisionProviderResult<constraint_solver_core::PredecisionFactoredDomain> {
        self.calls.set(self.calls.get() + 1);
        PredecisionProviderResult::unsupported()
    }
}

#[derive(Clone)]
struct StateProvider {
    response: PredecisionProviderResult<PredecisionStateRef>,
}

impl PredecisionStateProvider<()> for StateProvider {
    fn state_ref(
        &self,
        _problem: &(),
        _request: &PredecisionStateRequest,
    ) -> PredecisionProviderResult<PredecisionStateRef> {
        self.response.clone()
    }
}

#[test]
fn state_provider_query_rejects_visit_substitution() {
    let state_value = state(b"state:visit");
    let request = PredecisionStateRequest::new(
        state_value.visit().clone(),
        coordinate(),
        state_value.policy_id(),
        state_value.prechoice_domain_id(),
    )
    .expect("typed state request");
    let provider = StateProvider {
        response: PredecisionProviderResult::from_validated(&request, state_value),
    };
    let changed = PredecisionStateRequest::new(
        SearchStateVisitIdentity {
            run_id: "run:provider".into(),
            ordinal: SearchStateVisitId(9),
        },
        coordinate(),
        "policy:provider",
        "domain:provider",
    )
    .expect("changed visit request");
    provider
        .query_state_ref(&(), &changed)
        .expect_err("visit substitution must fail before state exposure");
}
