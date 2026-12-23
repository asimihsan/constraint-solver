// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws for readable configuration evidence.
//!
//! A run carries the resolved configuration value itself. Tests therefore
//! compare typed values and readable fields directly; there is no parallel
//! opaque representation or join key.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use constraint_solver_lns::{DeterministicRng, LifecycleEvent, RetentionPolicy, RunSequence};
use constraint_solver_lns_config::{DestroyConfig, FreedConfig, SearchConfig, solve_declared};

mod support;
use support::{PHASE_WORK_TOML, nonzero_u64, nonzero_usize, phase_work_config, six_queens};

fn base_config() -> SearchConfig {
    SearchConfig::builder()
        .budget_iterations(nonzero_u64(500))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::RandomK)
        .phase_work(phase_work_config())
        .build()
}

/// Sparse and explicit documents resolve to the same typed configuration.
#[test]
fn document_spelling_resolves_to_the_same_value() {
    let sparse_document = format!(
        "{}{}",
        r#"
budget_iterations = 500
freed = "RandomK"

[destroy.Fixed]
size = 2
"#,
        PHASE_WORK_TOML
    );
    let sparse: SearchConfig =
        toml::from_str(&sparse_document).expect("the sparse document parses");

    let explicit_document = format!(
        "{}{}",
        r#"
budget_iterations = 500
freed = "RandomK"
acceptance = "Greedy"

[destroy.Fixed]
size = 2
"#,
        PHASE_WORK_TOML
    );
    let explicit: SearchConfig =
        toml::from_str(&explicit_document).expect("the explicit document parses");

    assert_eq!(sparse, explicit);
    assert_eq!(sparse, base_config());
}

/// Serialized evidence stays readable as named fields and variants.
#[test]
fn serialized_configuration_exposes_the_resolved_fields() {
    let value = serde_json::to_value(base_config()).expect("plain config serializes");

    assert_eq!(
        value,
        serde_json::json!({
            "budget_iterations": 500_u64,
            "destroy": { "Fixed": { "size": 2_u64 } },
            "freed": "RandomK",
            "termination": "Budget",
            "acceptance": "Greedy",
            "stagnation": null,
            "phase_work": {
                "selection": 100_000_u64,
                "realization": 100_000_u64,
                "repair_construction": 100_000_u64,
                "backend": 100_000_u64,
                "materialization": 100_000_u64,
                "evaluation": {
                    "evaluations": 10000_u64,
                    "constraint_tests": 100_000_u64,
                    "soft_objective_evaluations": 10000_u64,
                },
                "validation": {
                    "validations": 10000_u64,
                    "decisions": 100_000_u64,
                    "constraint_tests": 100_000_u64,
                    "soft_objective_evaluations": 10000_u64,
                    "evaluation_comparisons": 10000_u64,
                },
            },
        })
    );
}

/// JSON evidence round-trips through the same typed validation boundary.
#[test]
fn readable_json_round_trips_to_the_typed_value() {
    let original = base_config();
    let value = serde_json::to_value(&original).expect("plain config serializes");
    let decoded: SearchConfig = serde_json::from_value(value).expect("config round-trips");

    assert_eq!(decoded, original);
}

/// A real run carries the resolved configuration in its owned start event.
#[test]
fn run_start_carries_the_readable_configuration_value() {
    let config = base_config();
    let problem = six_queens();
    let expected = config
        .resolve_with_retention(&problem, RetentionPolicy::Full)
        .expect("the fixed destroy schedule binds to six queens");
    let mut runs = RunSequence::new();
    let result = solve_declared()
        .config(config)
        .problem(problem)
        .rng(&DeterministicRng::new(4))
        .runs(&mut runs)
        .maybe_retention(Some(RetentionPolicy::Full))
        .call()
        .expect("the fixed destroy schedule binds to six queens")
        .run_to_terminal();

    let Some(LifecycleEvent::Start(start)) = result.recorder().events().first() else {
        panic!("the first owned event must be run start");
    };
    assert_eq!(start.configuration, expected);
    assert_eq!(result.configuration, expected);
    assert!(
        matches!(
            result.recorder().events().last(),
            Some(LifecycleEvent::Terminal(_))
        ),
        "the owned event stream must close with the terminal event",
    );
}
