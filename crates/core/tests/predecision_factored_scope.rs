// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Selected-action authority checks for factored predecision domains.

#![expect(clippy::expect_used, reason = "contract fixtures fail loudly")]

use constraint_solver_core::{
    CompletionOracle, DestroyOperatorKind, DomainClassification, DomainDimensionManifest,
    DomainScope, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, ExhaustivenessManifest,
    FiniteEnumeratedDimension, FiniteOccurrenceDecision, LnsDecisionExecutionContext,
    LnsOperatorAction, LnsOperatorId, LnsStepDecisionIdentity, OperatorExhaustivenessManifest,
    OperatorRegistry, OracleValidationContext, PredecisionDomainValidationError,
    PredecisionFactoredDomain, PredecisionStateRef, SearchStateVisitId, SearchStateVisitIdentity,
    enumerate_finite,
};

fn manifest() -> ExhaustivenessManifest {
    let operator = |id: &str| OperatorExhaustivenessManifest {
        operator_id: LnsOperatorId::from(id),
        dimensions: vec![DomainDimensionManifest {
            dimension_id: "position".into(),
            classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                cardinality: 1,
                value_source_identity: format!("source:{id}"),
            }),
        }],
    };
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
            operator_ids: vec![
                LnsOperatorId::from("operator:a"),
                LnsOperatorId::from("operator:b"),
            ],
        },
        operators: vec![operator("operator:a"), operator("operator:b")],
    }
}

fn state() -> PredecisionStateRef {
    let coordinate = LnsStepDecisionIdentity {
        run_id: "run:scope".into(),
        outer_iteration: 0,
        execution: LnsDecisionExecutionContext::Ordinary,
        phase_instance_ordinal: None,
        trajectory_ordinal: None,
        step_decision_ordinal: 0,
    };
    PredecisionStateRef::from_canonical_bytes(
        b"state:scope",
        "policy:v1",
        "domain:v1",
        SearchStateVisitIdentity {
            run_id: coordinate.run_id.clone(),
            ordinal: SearchStateVisitId(0),
        },
        coordinate,
    )
    .expect("state")
}

#[test]
fn certificate_for_operator_b_cannot_seal_operator_a() {
    let manifest = manifest();
    let state = state();
    let context = OracleValidationContext::for_predecision(&manifest, &state, "deterministic:v1")
        .expect("context");
    let outcome = enumerate_finite(
        DomainScope::new("operator:b", "position").expect("scope"),
        1,
        [7_u8],
        |value| {
            Ok(FiniteOccurrenceDecision::Candidate {
                fingerprint: vec![*value],
            })
        },
    )
    .expect("finite outcome");
    let oracle = CompletionOracle::new();
    let certificate = oracle
        .certify_finite(&context, outcome)
        .expect("certificate");
    let classification = manifest.validate().expect("classification");
    let error = PredecisionFactoredDomain::certify_and_seal(
        &oracle,
        &context,
        certificate,
        state,
        LnsOperatorAction::new("operator:a", DestroyOperatorKind::domain("family:a")),
        manifest,
        classification,
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
    .expect_err("foreign operator proof must fail closed");
    assert!(matches!(
        error,
        constraint_solver_core::PredecisionCertificationError::Domain(
            PredecisionDomainValidationError::ActionNotInManifest
        )
    ));
}
