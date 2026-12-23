// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fixed known-answer contracts for the incidence-weighted config node.

#![allow(
    clippy::expect_used,
    reason = "KAT scaffolding fails loudly when its fixed fixture is invalid"
)]

use constraint_solver_lns::{DeterministicRng, IncidenceWeighted, RetentionPolicy, RunSequence};
use constraint_solver_lns_config::{DestroyConfig, FreedConfig, SearchConfig, solve_declared};

mod support;
use support::{
    PHASE_WORK_TOML, assert_configured_replays_direct, nonzero_u64, nonzero_usize,
    phase_work_config, six_queens,
};

fn weighted_config() -> SearchConfig {
    weighted_config_with_floor(1)
}

fn weighted_config_with_floor(floor: u64) -> SearchConfig {
    SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::IncidenceWeighted {
            floor: nonzero_u64(floor),
        })
        .phase_work(phase_work_config())
        .build()
}

#[test]
fn weighted_node_round_trips_and_rejects_zero_floor() {
    let base_document = "
budget_iterations = 200
destroy = { Fixed = { size = 2 } }
freed = { IncidenceWeighted = { floor = 1 } }
";
    let document = format!("{base_document}{PHASE_WORK_TOML}");
    let parsed: SearchConfig = toml::from_str(&document).expect("the weighted node parses");
    assert_eq!(parsed, weighted_config());
    let serialized = toml::to_string(&parsed).expect("the weighted node serializes");
    assert_eq!(
        toml::from_str::<SearchConfig>(&serialized).expect("round-trip"),
        parsed
    );

    let zero_floor = document.replace("floor = 1", "floor = 0");
    toml::from_str::<SearchConfig>(&zero_floor).expect_err("a zero floor must fail at parsing");

    let unknown_field = document.replace("floor = 1", "floor = 1, flooor = 9");
    toml::from_str::<SearchConfig>(&unknown_field)
        .expect_err("a misspelled weighted field must fail at parsing");
    serde_json::from_str::<FreedConfig>(r#"{"IncidenceWeighted":{"floor":1,"flooor":9}}"#)
        .expect_err("the public wire node rejects unknown fields independently");
    assert_eq!(
        serde_json::from_str::<FreedConfig>(r#""RandomK""#).expect("RandomK JSON parses"),
        FreedConfig::RandomK
    );
    assert_eq!(
        serde_json::from_str::<FreedConfig>(r#""ConflictedK""#).expect("ConflictedK JSON parses"),
        FreedConfig::ConflictedK
    );
}

#[test]
fn weighted_mapping_replays_the_direct_policy() {
    let config = weighted_config_with_floor(2);
    let rng = DeterministicRng::new(41);
    let configured = assert_configured_replays_direct(
        &config,
        IncidenceWeighted::with_floor(nonzero_u64(2)),
        &rng,
    );

    let floor_one_config = weighted_config();
    let mut runs = RunSequence::new();
    let floor_one = solve_declared()
        .config(floor_one_config)
        .problem(six_queens())
        .rng(&rng)
        .runs(&mut runs)
        .maybe_retention(Some(RetentionPolicy::Full))
        .call()
        .expect("six queens has a non-zero variable count")
        .run_to_terminal();
    assert_ne!(
        configured.events(),
        floor_one.recorder().events(),
        "the fixture distinguishes the runtime floor"
    );
}
