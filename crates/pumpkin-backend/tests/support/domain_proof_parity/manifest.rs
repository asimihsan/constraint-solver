// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared manifests and completion-checker fixtures.

use constraint_solver_core::{
    DomainClassification, DomainDimensionManifest, EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
    ExhaustivenessManifest, FiniteEnumeratedDimension, LnsOperatorId,
    OperatorExhaustivenessManifest, OperatorRegistry, SamplingStratum, StratificationPolicy,
};

pub(crate) const ROOT_STATE_IDENTITY: &str = "domain-parity/root-state/v1";
pub(crate) const CHECKER_IDENTITY: &str = "domain-parity/checker/v1";

pub(crate) fn tree_manifest(
    schema: &str,
    revision: &str,
    capability: &str,
) -> ExhaustivenessManifest {
    let operator_id = LnsOperatorId::from("branch");
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: schema.to_owned(),
        operator_registry_identity: "domain-parity/registry/v1".to_owned(),
        model_state_identity: revision.to_owned(),
        configuration_identity: "domain-parity/config/v1".to_owned(),
        work_policy_identity: capability.to_owned(),
        generator_identity: "domain-parity/binary-tree/v1".to_owned(),
        ordering_identity: "domain-parity/zero-then-one/v1".to_owned(),
        deduplication_identity: "domain-parity/path/v1".to_owned(),
        proof_checker_identity: CHECKER_IDENTITY.to_owned(),
        sampling_policy_identity: "domain-parity/no-sampling/v1".to_owned(),
        registry: OperatorRegistry {
            operator_ids: vec![operator_id.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id,
            dimensions: vec![DomainDimensionManifest {
                dimension_id: "bit".to_owned(),
                classification: DomainClassification::FiniteEnumerated(FiniteEnumeratedDimension {
                    cardinality: 2,
                    value_source_identity: "domain-parity/bits/v1".to_owned(),
                }),
            }],
        }],
    }
}

pub(crate) fn mixed_manifest() -> ExhaustivenessManifest {
    let operator_id = LnsOperatorId::from("hybrid");
    ExhaustivenessManifest {
        schema_version: EXHAUSTIVENESS_MANIFEST_SCHEMA_VERSION,
        schema_identity: "domain-parity/mixed-schema/v1".to_owned(),
        operator_registry_identity: "domain-parity/mixed-registry/v1".to_owned(),
        model_state_identity: "domain-parity/mixed-state/v1".to_owned(),
        configuration_identity: "domain-parity/mixed-config/v1".to_owned(),
        work_policy_identity: "domain-parity/mixed-work/v1".to_owned(),
        generator_identity: "domain-parity/mixed-generator/v1".to_owned(),
        ordering_identity: "domain-parity/mixed-ordering/v1".to_owned(),
        deduplication_identity: "domain-parity/mixed-dedup/v1".to_owned(),
        proof_checker_identity: "domain-parity/mixed-checker/v1".to_owned(),
        sampling_policy_identity: "domain-parity/mixed-sampling/v1".to_owned(),
        registry: OperatorRegistry {
            operator_ids: vec![operator_id.clone()],
        },
        operators: vec![OperatorExhaustivenessManifest {
            operator_id,
            dimensions: vec![
                DomainDimensionManifest {
                    dimension_id: "finite".to_owned(),
                    classification: DomainClassification::FiniteEnumerated(
                        FiniteEnumeratedDimension {
                            cardinality: 2,
                            value_source_identity: "domain-parity/mixed-finite/v1".to_owned(),
                        },
                    ),
                },
                DomainDimensionManifest {
                    dimension_id: "sample".to_owned(),
                    classification: DomainClassification::Unbounded {
                        reason: "unbounded domain represented by deterministic sample".to_owned(),
                        stratification: StratificationPolicy {
                            policy_identity: "domain-parity/mixed-strata/v1".to_owned(),
                            strata: vec![
                                SamplingStratum {
                                    identity: "cold".to_owned(),
                                    requested_count: 1,
                                },
                                SamplingStratum {
                                    identity: "hot".to_owned(),
                                    requested_count: 2,
                                },
                            ],
                        },
                    },
                },
            ],
        }],
    }
}
