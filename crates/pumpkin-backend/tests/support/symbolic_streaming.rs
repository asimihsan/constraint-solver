// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared large symbolic streaming fixture.

#![expect(
    clippy::redundant_pub_crate,
    reason = "integration-test support is a private module shared by separate test crates"
)]

use constraint_solver_core::{
    CpConstraint, CpModel, CpVariable, DomainClassification, DomainDimensionManifest, DomainScope,
    EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION, ExhaustivenessManifest, FiniteSymbolicDimension,
    LnsOperatorId, OperatorExhaustivenessManifest, OperatorRegistry, OracleValidationContext,
    SymbolicObjectivePolicy, SymbolicTiePolicy, SymbolicVariableDomain,
    domain_enumeration::{
        SymbolicBlockingPolicy, SymbolicCpRequest, SymbolicOrderedProjection,
        SymbolicProjectionDecision, SymbolicProjectionEvaluator, SymbolicReplayPolicy,
        SymbolicRequestRole, SymbolicValueBinding, ValidatedSymbolicCpRequest,
    },
};

pub(crate) fn large_request(infeasible: bool) -> ValidatedSymbolicCpRequest {
    let mut manifest = manifest();
    let values = (0_i32..4_i32).map(i64::from).collect::<Vec<_>>();
    let symbolic_values = (0_i32..4_i32).map(|value| (value.to_string(), i64::from(value)));
    let variables = (0_i32..6_i32)
        .map(|index| SymbolicVariableDomain {
            variable_id: format!("x{index}"),
            values: (0_i32..4_i32).map(|value| value.to_string()).collect(),
        })
        .collect::<Vec<_>>();
    if let DomainClassification::FiniteSymbolic(dimension) =
        &mut manifest.operators[0].dimensions[0].classification
    {
        dimension.variables = variables;
        dimension.domain_size_bound = 4_u64.pow(6);
    }
    let context = OracleValidationContext::new(
        &manifest,
        "large-symbolic/root/v1",
        "seed:7/stream:large/cursor:0",
    )
    .expect("large context");
    let base_model = (0_i32..6_i32).fold(CpModel::new("large-symbolic"), |model, index| {
        model.with_variable(CpVariable::new(format!("x{index}"), values.clone()))
    });
    let model = if infeasible {
        base_model
            .with_constraint(CpConstraint::EqualsConstant {
                variable: "x0".into(),
                value: 0,
            })
            .with_constraint(CpConstraint::EqualsConstant {
                variable: "x0".into(),
                value: 1,
            })
    } else {
        base_model
    };
    let bindings = (0_i32..6_i32)
        .map(|index| {
            SymbolicValueBinding::new(
                format!("x{index}"),
                format!("x{index}"),
                symbolic_values.clone(),
            )
        })
        .collect();
    SymbolicCpRequest::new(
        &manifest,
        &context,
        DomainScope::new("move", "position").expect("scope"),
        model,
        bindings,
        SymbolicRequestRole::ExhaustiveTree,
        vec!["x0".to_owned()],
        SymbolicBlockingPolicy::FullAssignment,
        SymbolicReplayPolicy::new("canonical-assignment/v1").expect("replay"),
    )
    .validate()
    .expect("large request")
}

#[derive(Clone, Copy)]
pub(crate) struct ProjectFirst;

impl SymbolicProjectionEvaluator for ProjectFirst {
    fn identity(&self) -> &str {
        "projection/v1"
    }

    fn evaluate(&self, projection: &SymbolicOrderedProjection) -> SymbolicProjectionDecision {
        SymbolicProjectionDecision::Candidate {
            fingerprint: projection
                .value("x0")
                .expect("projected x0")
                .as_bytes()
                .to_vec(),
        }
    }
}

fn manifest() -> ExhaustivenessManifest {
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
                    variables: Vec::new(),
                    proof_system_identity: "cp/v1".to_owned(),
                    objective: Some(SymbolicObjectivePolicy {
                        objective_identity: "distance/v1".to_owned(),
                        tie_policy: SymbolicTiePolicy::CanonicalRepresentative,
                    }),
                    domain_size_bound: 1,
                }),
            }],
        }],
    }
}
