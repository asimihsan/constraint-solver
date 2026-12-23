// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! One checked prior owns cap admission on native and real-browser WASM.

#![allow(
    clippy::expect_used,
    reason = "public contract fixtures fail loudly at the actual admission boundary"
)]

use std::num::NonZeroU64;

use constraint_solver_core::{
    DIRICHLET_TS_CLASS_COUNT, DirichletClassPriors, DirichletPriorError, DirichletPriorTable,
    DirichletTsConfig, DiscountedDirichletArmState, LnsSearchConfig, LnsSearchConfigError,
    MAX_PRIOR_MILLI_COUNTS, OperatorSelectionPolicy,
};
use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

fn search_config(policy: DirichletTsConfig) -> LnsSearchConfig {
    let mut config = LnsSearchConfig::synthetic(17, 8);
    config.neighborhood.operator_selection =
        OperatorSelectionPolicy::DirichletTs { config: policy };
    config
}

fn config_with_raw_table(table: Value) -> Value {
    let mut wire = serde_json::to_value(search_config(DirichletTsConfig::robust_default()))
        .expect("the whole valid config serializes");
    wire["neighborhood"]["operator_selection"]["dirichlet-ts"]["config"]["class_priors"] = table;
    wire
}

/// Every real class index retains its original typed rejection operands.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn every_class_rejects_over_cap_construction_without_clamping() {
    for class_index in 0..DIRICHLET_TS_CLASS_COUNT {
        for milli_counts in [MAX_PRIOR_MILLI_COUNTS + 1, u64::MAX] {
            let mut counts = [0; DIRICHLET_TS_CLASS_COUNT];
            counts[class_index] = milli_counts;
            let expected = Err(DirichletPriorError::TooLarge {
                class_index,
                milli_counts,
            });
            assert_eq!(
                DirichletClassPriors::new(counts),
                expected,
                "the public constructor must preserve the exact invalid class and value"
            );
            assert_eq!(
                DirichletClassPriors::try_from(counts),
                expected,
                "the checked serde conversion must use the same constructor authority"
            );
        }
    }
}

/// Zero and the inclusive cap survive all public value conversion paths.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn every_class_preserves_valid_boundary_values() {
    for class_index in 0..DIRICHLET_TS_CLASS_COUNT {
        for milli_counts in [0, MAX_PRIOR_MILLI_COUNTS] {
            let mut counts = [0; DIRICHLET_TS_CLASS_COUNT];
            counts[class_index] = milli_counts;
            let prior = DirichletClassPriors::new(counts).expect("both boundaries are valid");
            assert_eq!(
                prior.milli_counts(),
                &counts,
                "admission must retain every count"
            );
            assert_eq!(
                <[u64; DIRICHLET_TS_CLASS_COUNT]>::from(prior),
                counts,
                "conversion back to raw values must remain lossless"
            );
            let wire = serde_json::to_value(prior).expect("a checked prior serializes");
            assert_eq!(
                wire,
                json!(counts),
                "the wire is the readable original array"
            );
            assert_eq!(
                serde_json::from_value::<DirichletClassPriors>(wire)
                    .expect("a valid boundary prior deserializes"),
                prior,
                "checked serde must retain the whole accepted prior"
            );
        }
    }
}

/// Each table tier rejects raw invalid priors before any root validator runs.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn every_table_tier_uses_checked_serde_admission() {
    for class_index in 0..DIRICHLET_TS_CLASS_COUNT {
        for milli_counts in [MAX_PRIOR_MILLI_COUNTS + 1, u64::MAX] {
            let mut counts = [0; DIRICHLET_TS_CLASS_COUNT];
            counts[class_index] = milli_counts;
            let original = DirichletPriorError::TooLarge {
                class_index,
                milli_counts,
            };
            for table in [
                json!({"default": counts}),
                json!({"by_family": {"destroy:authority": counts}}),
                json!({"by_operator": {"operator:authority": counts}}),
            ] {
                let error = serde_json::from_value::<LnsSearchConfig>(config_with_raw_table(table))
                    .expect_err("an invalid prior must not produce a root config to validate");
                assert_eq!(
                    error.classify(),
                    serde_json::error::Category::Data,
                    "rejection must be checked prior admission rather than malformed JSON"
                );
                assert!(
                    error.to_string().contains(&original.to_string()),
                    "the serde presentation must retain the actual constructor's class and value"
                );
            }
        }
    }
}

/// Table construction and complete root serialization carry the admitted value.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn valid_boundary_tables_preserve_whole_config_and_canonical_values() {
    for counts in [
        [0; DIRICHLET_TS_CLASS_COUNT],
        [MAX_PRIOR_MILLI_COUNTS; DIRICHLET_TS_CLASS_COUNT],
    ] {
        let prior = DirichletClassPriors::new(counts).expect("all classes are within the cap");
        let table = DirichletPriorTable::uniform()
            .with_default(prior)
            .with_family("destroy:authority", prior)
            .with_operator("operator:authority", prior);
        assert_eq!(
            table.default_priors(),
            &prior,
            "fallback retains the checked value"
        );
        assert_eq!(
            table
                .family_entries()
                .map(|(identity, value)| (identity.as_str(), *value))
                .collect::<Vec<_>>(),
            vec![("destroy:authority", prior)],
            "the family tier retains its original checked value and identity"
        );
        assert_eq!(
            table
                .operator_entries()
                .map(|(identity, value)| (identity.as_str(), *value))
                .collect::<Vec<_>>(),
            vec![("operator:authority", prior)],
            "the operator tier retains its original checked value and identity"
        );
        let config = search_config(DirichletTsConfig {
            class_priors: Some(table),
            ..DirichletTsConfig::robust_default()
        });
        let mut table_wire = json!({
            "by_family": {"destroy:authority": counts},
            "by_operator": {"operator:authority": counts},
        });
        if counts != [0; DIRICHLET_TS_CLASS_COUNT] {
            table_wire["default"] = json!(counts);
        }
        let expected = config_with_raw_table(table_wire);
        assert_eq!(
            serde_json::to_value(&config).expect("the whole config serializes"),
            expected,
            "valid whole-config wire values must remain unchanged, including zero omission"
        );
        let decoded: LnsSearchConfig =
            serde_json::from_value(expected.clone()).expect("the whole valid config deserializes");
        assert_eq!(
            decoded, config,
            "all accepted policy values survive checked serde"
        );
        let validated = decoded
            .validate()
            .expect("all admitted prior tiers validate");
        assert_eq!(
            validated.config(),
            &config,
            "root validation carries the complete config"
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&validated.canonical_json())
                .expect("canonical JSON is readable"),
            expected,
            "canonicalization must not change any accepted policy or config value"
        );
    }
}

/// Remaining scalar failures retain their complete original error identities.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn scalar_bounds_remain_independent_of_checked_prior_admission() {
    let valid = DirichletTsConfig {
        cold_start_min_pulls: NonZeroU64::new(10_000).expect("the cap is positive"),
        decay_half_life_decisions: NonZeroU64::new(1_000_000_000),
        class_priors: Some(
            DirichletPriorTable::uniform().with_default(
                DirichletClassPriors::new([MAX_PRIOR_MILLI_COUNTS; DIRICHLET_TS_CLASS_COUNT])
                    .expect("the prior cap is inclusive"),
            ),
        ),
    };
    search_config(valid.clone())
        .validate()
        .expect("both scalar caps are inclusive");
    let cases = [
        (
            DirichletTsConfig {
                cold_start_min_pulls: NonZeroU64::new(10_001).expect("the value is positive"),
                ..valid.clone()
            },
            LnsSearchConfigError::DirichletTsColdStartMinPullsOutOfRange {
                value: 10_001,
                maximum: 10_000,
            },
        ),
        (
            DirichletTsConfig {
                decay_half_life_decisions: NonZeroU64::new(1_000_000_001),
                ..valid
            },
            LnsSearchConfigError::DirichletTsDecayHalfLifeOutOfRange {
                value: 1_000_000_001,
                maximum: 1_000_000_000,
            },
        ),
    ];
    for (policy, expected) in cases {
        assert_eq!(
            search_config(policy).validate(),
            Err(expected),
            "removing the impossible prior branch must preserve actual scalar errors"
        );
    }
}

/// The existing zero-prior and sampler defaults keep the versioned behavior.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn defaults_still_seed_no_counts_and_keep_the_same_sampling_scheme() {
    let default = DirichletTsConfig::default();
    assert_eq!(
        default,
        DirichletTsConfig::robust_default(),
        "the policy default is unchanged"
    );
    assert_eq!(
        default.scheme_label(),
        "dirichlet-ts/v1",
        "the sampling contract is unchanged"
    );
    assert_eq!(
        serde_json::to_value(default).expect("the default policy serializes"),
        json!({"cold_start_min_pulls": 1_u64}),
        "default policy JSON must remain the readable original value"
    );
    assert_eq!(
        DirichletClassPriors::default(),
        DirichletClassPriors::uniform(),
        "the default prior remains uniform"
    );
    assert_eq!(
        DiscountedDirichletArmState::seeded(Some(&DirichletClassPriors::uniform())),
        DiscountedDirichletArmState::seeded(None),
        "an admitted zero prior and no prior seed the exact same arm"
    );
}
