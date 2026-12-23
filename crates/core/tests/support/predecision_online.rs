// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Authority-backed providers for online predecision tests.

#![expect(
    clippy::expect_used,
    clippy::redundant_pub_crate,
    dead_code,
    reason = "fixture authority fails loudly and is shared with its parent integration test"
)]

use std::cell::RefCell;

use constraint_solver_core::*;

pub(crate) struct AuthorityProvider {
    effective_config_id: String,
    calls: RefCell<Vec<&'static str>>,
    ineligible_actions: Vec<String>,
}

impl AuthorityProvider {
    pub(crate) const fn new(effective_config_id: String) -> Self {
        Self {
            effective_config_id,
            calls: RefCell::new(Vec::new()),
            ineligible_actions: Vec::new(),
        }
    }

    pub(crate) fn with_ineligible_action(mut self, operator_id: &str) -> Self {
        self.ineligible_actions.push(operator_id.to_owned());
        self
    }

    pub(crate) fn calls(&self) -> std::cell::Ref<'_, Vec<&'static str>> {
        self.calls.borrow()
    }

    pub(crate) fn into_calls(self) -> Vec<&'static str> {
        self.calls.into_inner()
    }
}

impl<P> PredecisionStateProvider<P> for AuthorityProvider {
    fn state_ref(
        &self,
        _problem: &P,
        request: &PredecisionStateRequest,
    ) -> PredecisionProviderResult<PredecisionStateRef> {
        self.calls.borrow_mut().push("state");
        let state = PredecisionStateRef::from_canonical_bytes(
            b"runtime:canonical-state",
            request.policy_id(),
            request.prechoice_domain_id(),
            request.visit().clone(),
            request.coordinate().clone(),
        )
        .expect("state authority");
        PredecisionProviderResult::from_validated(request, state)
    }

    fn run_start_authority(
        &self,
        _problem: &P,
        request: &PredecisionRunStartRequest,
    ) -> PredecisionProviderResult<PredecisionRunStartAuthority> {
        self.calls.borrow_mut().push("run-start");
        let authority = PredecisionRunStartAuthority {
            state: request.state().clone(),
            configurations: certified_configuration_domain(
                request.state(),
                &self.effective_config_id,
            ),
        };
        PredecisionProviderResult::from_validated(request, authority)
    }
}

impl<P> PredecisionOperatorDomainProvider<P> for AuthorityProvider {
    fn operator_domain(
        &self,
        _problem: &P,
        request: &PredecisionOperatorDomainRequest,
    ) -> PredecisionProviderResult<PredecisionOperatorDomain> {
        self.calls.borrow_mut().push("operator");
        let entries = request
            .configured_actions()
            .iter()
            .cloned()
            .enumerate()
            .map(|(index, action)| {
                let ordinal = u64::try_from(index).expect("bounded operator ordinal");
                if self
                    .ineligible_actions
                    .iter()
                    .any(|operator_id| operator_id == action.operator_id.as_str())
                {
                    PredecisionOperatorEntry::ineligible(
                        ordinal,
                        action,
                        PredecisionOperatorIneligibilityReason::PreconditionsUnsatisfied,
                    )
                } else {
                    PredecisionOperatorEntry::eligible(ordinal, action)
                }
            })
            .collect();
        PredecisionProviderResult::from_validated(
            request,
            certified_operator_domain(request.state(), entries),
        )
    }
}

impl<P> PredecisionNeighborhoodDomainProvider<P> for AuthorityProvider {
    fn neighborhood_domain(
        &self,
        _problem: &P,
        request: &PredecisionNeighborhoodDomainRequest,
    ) -> PredecisionProviderResult<PredecisionFactoredDomain> {
        self.calls.borrow_mut().push("neighborhood");
        PredecisionProviderResult::from_validated(request, unsupported_factored(request))
    }
}

impl<P> PredecisionRepairDomainProvider<P> for AuthorityProvider {
    fn repair_domain(
        &self,
        _problem: &P,
        request: &PredecisionRepairDomainRequest,
        _neighborhood: &Neighborhood,
        _subproblem: &RepairSubproblem,
    ) -> PredecisionProviderResult<PredecisionFactoredDomain> {
        self.calls.borrow_mut().push("repair");
        PredecisionProviderResult::from_validated(
            request,
            unsupported_factored_parts(request.state().clone(), request.selected_action().clone()),
        )
    }
}

impl<P> PredecisionProposalPoolProvider<P> for AuthorityProvider {
    fn proposal_pool(
        &self,
        _problem: &P,
        request: &PredecisionProposalPoolRequest,
        projection: &PredecisionProposalPoolProjection,
    ) -> PredecisionProviderResult<PredecisionProposalPool> {
        self.calls.borrow_mut().push("proposal");
        PredecisionProviderResult::from_validated(request, certified_proposal_pool(projection))
    }
}

pub(crate) fn action(id: &str) -> LnsOperatorAction {
    let mut action =
        LnsOperatorAction::new(id, DestroyOperatorKind::domain(format!("family:{id}")));
    action.repair_pool = Some(RepairPoolOptions::default());
    action
}

fn manifest(operator_id: &str, dimension_id: &str, cardinality: u64) -> ExhaustivenessManifest {
    let operator = LnsOperatorId::from(operator_id);
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "schema:runtime".into(),
        operator_registry_identity: "registry:runtime".into(),
        model_state_identity: "state:runtime".into(),
        configuration_identity: "config:runtime".into(),
        work_policy_identity: "work:runtime".into(),
        generator_identity: "generator:runtime".into(),
        ordering_identity: "ordering:runtime".into(),
        deduplication_identity: "dedup:runtime".into(),
        proof_checker_identity: "checker:runtime".into(),
        sampling_policy_identity: "sampling:runtime".into(),
        registry: OperatorRegistry {
            operator_ids: vec![operator.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id: operator,
            dimensions: vec![DomainDimensionManifest {
                dimension_id: dimension_id.into(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality,
                    value_source_identity: "source:runtime".into(),
                }),
            }],
        }],
    }
}

fn certified_configuration_domain(
    state: &PredecisionStateRef,
    effective_config_id: &str,
) -> PredecisionSearchConfigurationDomain {
    let rows = vec![PredecisionConfigurationEntry::eligible(
        0,
        effective_config_id,
    )];
    let manifest = manifest("operator:runtime-config", "configuration", 1);
    let context =
        OracleValidationContext::for_predecision(&manifest, state, "deterministic:runtime")
            .expect("oracle context");
    let outcome = enumerate_finite(
        DomainScope::new("operator:runtime-config", "configuration").expect("scope"),
        1,
        &rows,
        |row| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: serde_json::to_vec(row).expect("row JSON"),
            })
        },
    )
    .expect("enumeration");
    let oracle = CompletionOracle::new();
    let certificate = oracle
        .certify_finite(&context, outcome)
        .expect("certificate");
    PredecisionSearchConfigurationDomain::certify_and_seal(
        &oracle,
        &context,
        certificate,
        state.clone(),
        "ordering:runtime-config",
        rows,
    )
    .expect("configuration domain")
}

fn certified_operator_domain(
    state: &PredecisionStateRef,
    entries: Vec<PredecisionOperatorEntry>,
) -> PredecisionOperatorDomain {
    let cardinality = u64::try_from(entries.len()).expect("bounded operator count");
    let manifest = manifest("operator:runtime-domain", "actions", cardinality);
    let context =
        OracleValidationContext::for_predecision(&manifest, state, "deterministic:runtime")
            .expect("operator oracle context");
    let outcome = enumerate_finite(
        DomainScope::new("operator:runtime-domain", "actions").expect("operator scope"),
        cardinality,
        &entries,
        |row| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: serde_json::to_vec(row).expect("operator row JSON"),
            })
        },
    )
    .expect("operator enumeration");
    let oracle = CompletionOracle::new();
    let certificate = oracle
        .certify_finite(&context, outcome)
        .expect("operator certificate");
    PredecisionOperatorDomain::certify_and_seal(
        &oracle,
        &context,
        certificate,
        state.clone(),
        "ordering:runtime-operator",
        entries,
    )
    .expect("operator domain")
}

fn unsupported_factored(
    request: &PredecisionNeighborhoodDomainRequest,
) -> PredecisionFactoredDomain {
    unsupported_factored_parts(request.state().clone(), request.selected_action().clone())
}

fn certified_proposal_pool(
    projection: &PredecisionProposalPoolProjection,
) -> PredecisionProposalPool {
    let candidates = projection.candidates().to_vec();
    let cardinality = u64::try_from(candidates.len()).expect("bounded proposal count");
    let manifest = manifest("operator:runtime-proposal", "proposals", cardinality);
    let context = OracleValidationContext::for_predecision(
        &manifest,
        projection.state(),
        "deterministic:runtime",
    )
    .expect("proposal oracle context");
    let outcome = enumerate_finite(
        DomainScope::new("operator:runtime-proposal", "proposals").expect("proposal scope"),
        cardinality,
        &candidates,
        |row| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: serde_json::to_vec(row).expect("proposal row JSON"),
            })
        },
    )
    .expect("proposal enumeration");
    let oracle = CompletionOracle::new();
    let certificate = oracle
        .certify_finite(&context, outcome)
        .expect("proposal certificate");
    PredecisionProposalPool::certify_and_seal_with_bound(
        &oracle,
        &context,
        certificate,
        projection.state().clone(),
        projection.declared_bound(),
        candidates,
        vec![PredecisionProposalEligibility::Admitted; usize::try_from(cardinality).expect("size")],
    )
    .expect("proposal pool")
}

fn unsupported_factored_parts(
    state: PredecisionStateRef,
    selected_action: LnsOperatorAction,
) -> PredecisionFactoredDomain {
    let manifest = manifest(selected_action.operator_id.as_str(), "factored", 0);
    let classification = manifest.validate().expect("manifest classification");
    PredecisionFactoredDomain::seal(
        state,
        selected_action,
        manifest,
        classification,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        PredecisionDomainDisposition::Unsupported {
            reason: PredecisionUnsupportedReason::BackendEvidenceUnavailable,
        },
        0,
    )
    .expect("factored domain")
}
