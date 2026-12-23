// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fixed config and runtime contracts for the conflict-frontier control.

#![allow(
    clippy::expect_used,
    reason = "KAT scaffolding fails loudly when its fixed fixture is invalid"
)]

use constraint_solver_lns::{
    AcceptancePolicy, ConflictWalk, ConflictedK, DestroySchedule, DestroySize, DeterministicRng,
};
use constraint_solver_lns_config::{DestroyConfig, FreedConfig, SearchConfig};

mod support;
use support::{
    DirectSolveRequest, PHASE_WORK_TOML, assert_configured_replays_direct, nonzero_u64,
    nonzero_usize, phase_work_config, resolve_full, six_queens, solve_direct,
};

fn conflict_walk_config() -> SearchConfig {
    SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::ConflictWalk)
        .phase_work(phase_work_config())
        .build()
}

#[test]
fn conflict_walk_node_round_trips() {
    let base_document = "
budget_iterations = 200
destroy = { Fixed = { size = 2 } }
freed = \"ConflictWalk\"
";
    let document = format!("{base_document}{PHASE_WORK_TOML}");
    let parsed: SearchConfig = toml::from_str(&document).expect("the walk node parses");
    assert_eq!(parsed, conflict_walk_config());
    let serialized = toml::to_string(&parsed).expect("the walk node serializes");
    assert_eq!(
        toml::from_str::<SearchConfig>(&serialized).expect("round-trip"),
        parsed
    );
    assert_eq!(
        serde_json::from_str::<FreedConfig>(r#""ConflictWalk""#).expect("the JSON node parses"),
        FreedConfig::ConflictWalk
    );
}

#[test]
fn conflict_walk_mapping_replays_the_direct_policy() {
    let config = conflict_walk_config();
    let rng = DeterministicRng::new(41);
    let configured = assert_configured_replays_direct(&config, ConflictWalk, &rng);

    let direct_problem = six_queens();
    let conflicted = solve_direct(DirectSolveRequest::new(
        resolve_full(&config, &direct_problem),
        direct_problem,
        ConflictedK,
        DestroySchedule::fixed(DestroySize::new(nonzero_usize(2))),
        AcceptancePolicy::greedy(),
        &rng,
    ));
    assert_ne!(
        configured.rng(),
        &conflicted.rng,
        "the fixture distinguishes ConflictWalk from ConflictedK dispatch"
    );
}
