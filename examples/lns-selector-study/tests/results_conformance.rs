// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Structural conformance checks over the deterministic study slice.

#![expect(
    clippy::expect_used,
    reason = "conformance fixtures fail loudly at malformed checked-in structures"
)]

use constraint_solver_example_lns_selector_study::manifest::{FixtureManifest, InitialAssignment};
use constraint_solver_example_lns_selector_study::protocol::{
    FIXTURE_MANIFEST_DOCUMENT, StudyProtocol,
};
use constraint_solver_example_lns_selector_study::report::{RowError, RunRow};
use constraint_solver_example_lns_selector_study::runner::run_replay_slice;
use constraint_solver_example_lns_selector_study::verification::{
    verify_replay_rows, verify_run_binding,
};
use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

fn protocol_and_manifest() -> (StudyProtocol, FixtureManifest) {
    let protocol = StudyProtocol::load().expect("checked-in protocol is valid");
    let manifest =
        serde_json::from_str(FIXTURE_MANIFEST_DOCUMENT).expect("fixture manifest is valid");
    (protocol, manifest)
}

fn without_timing(mut rows: Vec<RunRow>) -> Vec<RunRow> {
    for row in &mut rows {
        row.wall_time_ns = 0;
    }
    rows
}

#[test]
fn replay_rows_cover_all_five_fixture_families_and_conform_structurally() {
    let (protocol, manifest) = protocol_and_manifest();
    let rows = run_replay_slice(&protocol);
    verify_replay_rows(&rows, &protocol, &manifest).expect("all replay rows conform");
    let mut fixtures = rows
        .iter()
        .map(|row| row.fixture_id.as_str())
        .collect::<Vec<_>>();
    fixtures.sort_unstable();
    fixtures.dedup();
    assert_eq!(
        fixtures,
        [
            "clustered-rectangles",
            "declared-nqueens-16",
            "q5",
            "sparse-er-24",
            "two-week",
        ]
    );
}

#[test]
fn protocol_comparison_is_structural_not_label_only() {
    let (protocol, manifest) = protocol_and_manifest();
    let mut rows = run_replay_slice(&protocol);
    rows[0].protocol.comparison_unit.push_str(" mutant");
    assert_eq!(
        verify_replay_rows(&rows, &protocol, &manifest),
        Err(RowError::ProtocolIdentityMismatch {
            fixture: rows[0].fixture_id.clone(),
            search_seed: rows[0].search_seed,
        })
    );
}

#[test]
fn full_initial_assignment_mutant_is_rejected_readably() {
    let (protocol, manifest) = protocol_and_manifest();
    let mut rows = run_replay_slice(&protocol);
    let row = rows
        .iter_mut()
        .find(|row| row.fixture_id == "q5")
        .expect("replay contains Q(5)");
    let InitialAssignment::GraphColours(colours) = &mut row.inputs.initial_assignment else {
        panic!("Q(5) must carry graph colours");
    };
    colours[0] = colours[0].saturating_add(1);
    let expected = RowError::FixtureInputMismatch {
        fixture: row.fixture_id.clone(),
        search_seed: row.search_seed,
    };
    assert_eq!(
        verify_replay_rows(&rows, &protocol, &manifest),
        Err(expected)
    );
}

#[test]
fn independent_replay_matches_every_non_timing_field() {
    let protocol = StudyProtocol::load().expect("checked-in protocol is valid");
    let first = without_timing(run_replay_slice(&protocol));
    let second = without_timing(run_replay_slice(&protocol));
    assert_eq!(first.len(), 26);
    assert_eq!(first, second);
}

#[test]
fn checked_in_fixture_manifest_is_the_exact_realized_structure() {
    let retained: FixtureManifest =
        serde_json::from_str(FIXTURE_MANIFEST_DOCUMENT).expect("fixture manifest is valid");
    assert_eq!(retained, FixtureManifest::realize());
}

#[test]
fn row_copied_from_another_search_seed_is_rejected_readably() {
    let (protocol, manifest) = protocol_and_manifest();
    let mut row = run_replay_slice(&protocol)
        .into_iter()
        .find(|row| row.fixture_id == "q5")
        .expect("replay contains Q(5)");
    let mut actual = row.rng.clone();
    actual.draws = 0;
    row.search_seed = 12;
    let expected = DeterministicRng::new(12).fork("search").evidence();
    assert_eq!(
        verify_run_binding(&row, &manifest),
        Err(RowError::SearchRngMismatch {
            fixture: "q5".to_owned(),
            search_seed: 12,
            expected: Box::new(expected),
            actual: Box::new(actual),
        }),
        "a copied outcome cannot acquire another cell identity by relabeling its row seed",
    );
}

#[test]
fn wrong_search_seed_namespace_and_stream_are_rejected_readably() {
    let (protocol, manifest) = protocol_and_manifest();
    let mut row = run_replay_slice(&protocol)
        .into_iter()
        .find(|row| row.fixture_id == "declared-nqueens-16")
        .expect("replay contains n-queens");
    let expected = DeterministicRng::new(row.search_seed)
        .fork("search")
        .evidence();
    row.rng = DeterministicRng::new(20_011)
        .fork("initial-assignment")
        .evidence();
    let actual = row.rng.clone();
    assert_eq!(
        verify_run_binding(&row, &manifest),
        Err(RowError::SearchRngMismatch {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
            expected: Box::new(expected),
            actual: Box::new(actual),
        }),
        "a start-generation seed and stream cannot stand in for the search stream",
    );
}

#[test]
fn wrong_instance_seed_derivation_is_rejected_readably() {
    let (protocol, manifest) = protocol_and_manifest();
    let mut row = run_replay_slice(&protocol)
        .into_iter()
        .find(|row| row.fixture_id == "sparse-er-24")
        .expect("replay contains the sparse graph");
    row.instance_seed = Some(10_012);
    assert_eq!(
        verify_run_binding(&row, &manifest),
        Err(RowError::FixtureSeedMismatch {
            fixture: row.fixture_id.clone(),
            search_seed: 11,
            expected_instance_seed: Some(10_011),
            actual_instance_seed: Some(10_012),
            expected_start_seed: None,
            actual_start_seed: None,
        }),
        "a manifest member from another cell cannot satisfy the seed derivation",
    );
}

#[test]
fn wrong_initial_score_is_rejected_from_readable_inputs() {
    let (protocol, manifest) = protocol_and_manifest();
    let mut row = run_replay_slice(&protocol)
        .into_iter()
        .find(|row| row.fixture_id == "q5")
        .expect("replay contains Q(5)");
    let expected_violations = row.initial_violations;
    row.initial_violations = row.initial_violations.saturating_add(1);
    assert_eq!(
        verify_run_binding(&row, &manifest),
        Err(RowError::InitialScoreMismatch {
            fixture: row.fixture_id.clone(),
            search_seed: row.search_seed,
            expected_violations,
            actual_violations: row.initial_violations,
            expected_quality: Vec::new(),
            actual_quality: Vec::new(),
        }),
        "the retained score must be derived from the retained graph and colouring",
    );
}
