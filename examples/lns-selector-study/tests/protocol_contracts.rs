// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Contract tests for the matched selector protocol.

use constraint_solver_example_lns_selector_study::manifest::FixtureManifest;
use constraint_solver_example_lns_selector_study::protocol::{
    ARMS, FIXTURE_MANIFEST_DOCUMENT, PREDICTIONS, PROTOCOL_DOCUMENT, PROTOCOL_ID, StudyProtocol,
};

#[test]
fn checked_in_protocol_loads_and_validates() {
    let protocol = StudyProtocol::load().expect("checked-in matched selector protocol is valid");
    assert_eq!(protocol.protocol_id, PROTOCOL_ID);
    assert_eq!(protocol.search_seeds, (0..50).collect::<Vec<_>>());
    assert_eq!(
        protocol.sparse_graph_instance_seeds,
        (10000..10050).collect::<Vec<_>>()
    );
    assert_eq!(
        protocol.nqueens_start_seeds,
        (20000..20050).collect::<Vec<_>>()
    );
    assert_eq!(
        protocol.scheduling_start_seeds,
        (30000..30050).collect::<Vec<_>>()
    );
    assert_eq!(protocol.arms, ARMS.map(str::to_owned).to_vec());
    assert_eq!(protocol.rows.expected_total, 1300);
    assert_eq!(protocol.deterministic_slice.expected_rows, 26);
}

#[test]
fn protocol_round_trips_without_a_second_authority() {
    let protocol = StudyProtocol::load().expect("checked-in matched selector protocol is valid");
    let serialized = toml::to_string(&protocol).expect("protocol serializes");
    let reparsed: StudyProtocol = toml::from_str(&serialized).expect("serialized protocol parses");
    assert_eq!(reparsed, protocol);
    assert_eq!(
        protocol.predictions,
        PREDICTIONS.map(str::to_owned).to_vec()
    );
}

#[test]
fn duplicate_seed_or_fixture_is_rejected_at_validation_boundary() {
    let mut protocol = StudyProtocol::load().expect("checked-in matched selector protocol is valid");
    protocol.search_seeds[1] = protocol.search_seeds[0];
    assert!(
        protocol.validate().is_err(),
        "duplicate search seed must be rejected"
    );

    let mut fixture_protocol = StudyProtocol::load().expect("checked-in matched selector protocol is valid");
    fixture_protocol.fixtures[1].id = fixture_protocol.fixtures[0].id.clone();
    assert!(
        fixture_protocol.validate().is_err(),
        "duplicate fixture id must be rejected"
    );
}

#[test]
fn inapplicable_fixture_fields_are_rejected_at_validation_boundary() {
    let mut protocol = StudyProtocol::load().expect("checked-in matched selector protocol is valid");
    protocol.fixtures[0].late_acceptance_history = Some(50);
    assert!(
        protocol.validate().is_err(),
        "Q(5) must not carry a scheduling-only history"
    );

    let mut scheduling_protocol = StudyProtocol::load().expect("checked-in matched selector protocol is valid");
    scheduling_protocol.fixtures[4].colors = Some(5);
    assert!(
        scheduling_protocol.validate().is_err(),
        "scheduling must not carry a colouring-only field"
    );
}

#[test]
fn checked_in_document_is_the_loaded_authority() {
    let from_document = StudyProtocol::parse(PROTOCOL_DOCUMENT).expect("included document parses");
    let from_load = StudyProtocol::load().expect("checked-in protocol is valid");
    assert_eq!(from_document, from_load);
}

#[test]
fn realized_instances_and_full_starts_match_the_readable_manifest() {
    let frozen: FixtureManifest =
        serde_json::from_str(FIXTURE_MANIFEST_DOCUMENT).expect("fixture manifest parses");
    assert_eq!(FixtureManifest::realize(), frozen);
}
