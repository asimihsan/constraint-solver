// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Manifest validation helpers for LNS ablation tests.

use std::collections::BTreeSet;

use serde::Deserialize;

/// Asserts that generated-fixture manifest rows reference real provider IDs.
pub fn assert_references_real_generated_fixture_ids(manifest: &str) {
    let fixture_ids = manifest_fixture_ids(manifest);
    for expected in [
        "circuit_allocation_candidate_paths/tiny-profit-cost",
        "routing_wavelength_assignment/two-demands-two-wavelengths",
        "label-placement/non-overlap",
        "orthogonal-routing/avoid-obstacle",
    ] {
        assert!(
            fixture_ids.contains(expected),
            "manifest should reference real fixture {expected}"
        );
    }

    let network_fixture_ids = network_fixture_provider_ids();
    let diagram_fixture_ids = diagram_layout_fixture_provider_ids();
    for fixture in fixture_ids
        .iter()
        .filter(|fixture| is_network_fixture_id(fixture))
    {
        assert!(
            network_fixture_ids.contains(fixture),
            "network manifest fixture should exist: {fixture}"
        );
    }
    for fixture in fixture_ids
        .iter()
        .filter(|fixture| is_diagram_layout_fixture_id(fixture))
    {
        assert!(
            diagram_fixture_ids.contains(fixture),
            "diagram-layout manifest fixture should exist: {fixture}"
        );
    }
}

fn network_fixture_provider_ids() -> BTreeSet<String> {
    crate::network_allocation::fixtures()
        .into_iter()
        .map(|fixture| fixture.id.to_owned())
        .collect()
}

fn diagram_layout_fixture_provider_ids() -> BTreeSet<String> {
    crate::diagram_layout::fixtures()
        .into_iter()
        .map(|fixture| fixture.id.to_owned())
        .collect()
}

fn manifest_fixture_ids(manifest: &str) -> BTreeSet<String> {
    let parsed_manifest = match toml::from_str::<LnsSmokeManifest>(manifest) {
        Ok(value) => value,
        Err(error) => panic!("lns smoke manifest should be valid TOML: {error}"),
    };
    parsed_manifest
        .cases
        .into_iter()
        .map(|case| case.fixture)
        .collect()
}

#[derive(Debug, Deserialize)]
struct LnsSmokeManifest {
    cases: Vec<LnsSmokeCase>,
}

#[derive(Debug, Deserialize)]
struct LnsSmokeCase {
    fixture: String,
}

fn is_network_fixture_id(fixture: &str) -> bool {
    fixture.starts_with("circuit_allocation_candidate_paths/")
        || fixture.starts_with("edge_disjoint_paths/")
        || fixture.starts_with("routing_wavelength_assignment/")
}

fn is_diagram_layout_fixture_id(fixture: &str) -> bool {
    fixture.contains('/')
        && !is_network_fixture_id(fixture)
        && !fixture.contains(':')
        && fixture != "diagram-ablation-shared-lane"
        && fixture != "diagram-ablation-label-repair"
        && fixture != "employee-scheduling-week"
}
