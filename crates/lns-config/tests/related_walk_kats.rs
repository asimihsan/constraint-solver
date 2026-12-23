// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fixed config and runtime contracts for arity-discounted related walks.

#![allow(
    clippy::expect_used,
    reason = "KAT scaffolding fails loudly when its fixed fixture is invalid"
)]

use constraint_solver_lns::{DeterministicRng, RelatedWalk};
use constraint_solver_lns_config::{DestroyConfig, FreedConfig, SearchConfig};

mod support;
use support::{
    PHASE_WORK_TOML, assert_configured_replays_direct, nonzero_u64, nonzero_usize,
    phase_work_config,
};

fn related_walk_config() -> SearchConfig {
    SearchConfig::builder()
        .budget_iterations(nonzero_u64(200))
        .destroy(DestroyConfig::Fixed {
            size: nonzero_usize(2),
        })
        .freed(FreedConfig::RelatedWalk)
        .phase_work(phase_work_config())
        .build()
}

#[test]
fn related_walk_node_round_trips() {
    let base_document = "
budget_iterations = 200
destroy = { Fixed = { size = 2 } }
freed = \"RelatedWalk\"
";
    let document = format!("{base_document}{PHASE_WORK_TOML}");
    let parsed: SearchConfig = toml::from_str(&document).expect("the related node parses");
    assert_eq!(
        parsed,
        related_walk_config(),
        "the TOML node resolves to the RelatedWalk configuration"
    );
    let serialized = toml::to_string(&parsed).expect("the related node serializes");
    assert_eq!(
        toml::from_str::<SearchConfig>(&serialized).expect("round-trip"),
        parsed,
        "the RelatedWalk TOML node round-trips"
    );
    assert_eq!(
        serde_json::from_str::<FreedConfig>(r#""RelatedWalk""#).expect("the JSON node parses"),
        FreedConfig::RelatedWalk,
        "the JSON node resolves to RelatedWalk"
    );
}

#[test]
fn related_walk_mapping_replays_the_direct_policy() {
    let config = related_walk_config();
    let rng = DeterministicRng::new(43);
    let configured = assert_configured_replays_direct(&config, RelatedWalk, &rng);
    assert!(
        !configured.events().is_empty(),
        "the fixture exercises configured runtime selection"
    );
}
