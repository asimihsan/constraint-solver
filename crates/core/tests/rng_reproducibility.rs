// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::expect_used,
    reason = "Integration tests should fail loudly when deterministic RNG setup breaks."
)]

//! Deterministic RNG and replay contract tests.

use constraint_solver_core::{
    DeterministicRng, MoveKey, ReproducibleRng as _, Rng as _, RngAlgorithm, RngEvidence,
};
use serde_json::json;

#[test]
fn rng_contract_types_are_native_worker_safe_when_needed() {
    assert_send_sync::<DeterministicRng>();
    assert_send_sync::<RngEvidence>();
}

#[test]
fn ids_stream_id_path_matches_rng_facade_stream_id() {
    let stream_id = constraint_solver_core::ids::RngStreamId::from("selector:bounded");
    let rng = DeterministicRng::with_stream(7, stream_id.as_str());

    assert_eq!(
        rng.evidence().stream_id.as_str(),
        "selector:bounded",
        "legacy ids::RngStreamId path should remain compatible with RNG APIs"
    );
}

#[test]
fn same_seed_and_stream_replay_the_same_sequence() {
    let mut first = DeterministicRng::with_stream(42, "selector:route-relax");
    let mut second = DeterministicRng::with_stream(42, "selector:route-relax");

    assert_eq!(
        draw_words(&mut first, 8),
        draw_words(&mut second, 8),
        "same seed and stream should replay the same random words"
    );
    assert_eq!(
        first.evidence(),
        second.evidence(),
        "same stream should carry identical RNG evidence"
    );
}

#[test]
fn pcg64dxsm_blake3_v2_golden_vector_is_stable() {
    let mut rng = DeterministicRng::with_stream(42, "selector:route-relax");

    assert_eq!(
        draw_words(&mut rng, 6),
        vec![
            14_453_783_904_470_106_313,
            2_893_438_208_697_478_210,
            997_976_230_339_267_954,
            5_047_225_850_978_522_734,
            11_646_246_640_700_702_476,
            448_192_342_714_998_095,
        ],
        "v2 algorithm output should not change without a new RngAlgorithm variant"
    );
}

#[test]
fn advance_matches_replayed_draws() {
    let mut replayed = DeterministicRng::with_stream(42, "selector:route-relax");
    let mut advanced = DeterministicRng::with_stream(42, "selector:route-relax");

    let replayed_prefix = draw_words(&mut replayed, 6);
    advanced.advance(6);

    assert_eq!(
        replayed.next_u64(),
        advanced.next_u64(),
        "jump-ahead should match replay after six draws"
    );
    assert_eq!(
        replayed_prefix,
        vec![
            14_453_783_904_470_106_313,
            2_893_438_208_697_478_210,
            997_976_230_339_267_954,
            5_047_225_850_978_522_734,
            11_646_246_640_700_702_476,
            448_192_342_714_998_095,
        ],
        "the replayed prefix should stay pinned to the golden vector"
    );
    assert_eq!(
        advanced.draws(),
        7,
        "advance plus one draw should count both"
    );
}

#[test]
fn rng_evidence_serializes_with_the_stable_algorithm_label() {
    let rng = DeterministicRng::with_stream(7, "selector:bounded");

    assert_eq!(
        serde_json::to_value(rng.evidence()).expect("RNG evidence should serialize"),
        json!({
            "algorithm": "constraint-solver-pcg64dxsm-blake3-v2",
            "seed": "7",
            "stream_id": "selector:bounded",
            "draws": "0",
        }),
        "serialized RNG evidence should use the public algorithm label"
    );
}

#[test]
fn seeds_and_streams_change_sequences() {
    let mut seed_a = DeterministicRng::with_stream(42, "selector:route-relax");
    let mut seed_b = DeterministicRng::with_stream(43, "selector:route-relax");
    let mut stream_b = DeterministicRng::with_stream(42, "selector:label-relax");

    assert_ne!(
        draw_words(&mut seed_a.clone(), 6),
        draw_words(&mut seed_b, 6),
        "different seeds should change the stream"
    );
    assert_ne!(
        draw_words(&mut seed_a, 6),
        draw_words(&mut stream_b, 6),
        "different stream IDs should change the stream"
    );
}

#[test]
fn forked_streams_are_independent_of_creation_order() {
    let first_root = DeterministicRng::new(99);
    let mut worker_0_first = first_root.fork("worker:0");
    let mut worker_1_first = first_root.fork("worker:1");

    let second_root = DeterministicRng::new(99);
    let mut worker_1_second = second_root.fork("worker:1");
    let mut worker_0_second = second_root.fork("worker:0");

    assert_eq!(
        draw_words(&mut worker_0_first, 5),
        draw_words(&mut worker_0_second, 5),
        "worker 0 stream should not depend on fork creation order"
    );
    assert_eq!(
        draw_words(&mut worker_1_first, 5),
        draw_words(&mut worker_1_second, 5),
        "worker 1 stream should not depend on fork creation order"
    );
}

#[test]
fn nested_forks_include_parent_stream_namespace() {
    let selector_a = DeterministicRng::with_stream(99, "selector:a");
    let selector_b = DeterministicRng::with_stream(99, "selector:b");
    let mut worker_a = selector_a.fork("worker:0");
    let mut worker_b = selector_b.fork("worker:0");

    assert_eq!(
        worker_a.evidence().stream_id.as_str(),
        "fork:10:selector:a>8:worker:0",
        "nested fork evidence should include an unambiguous parent stream namespace"
    );
    assert_ne!(
        draw_words(&mut worker_a, 4),
        draw_words(&mut worker_b, 4),
        "same child ID under different parents should not collide"
    );
}

#[test]
fn nested_fork_evidence_does_not_collide_on_delimiter_bearing_ids() {
    let left_parent = DeterministicRng::with_stream(99, "selector:a");
    let right_parent = DeterministicRng::with_stream(99, "selector:a/worker:0");
    let mut left = left_parent.fork("worker:0/phase");
    let mut right = right_parent.fork("phase");

    assert_ne!(
        left.evidence().stream_id,
        right.evidence().stream_id,
        "nested fork evidence should encode segment boundaries unambiguously"
    );
    assert_ne!(
        draw_words(&mut left, 4),
        draw_words(&mut right, 4),
        "delimiter-bearing stream IDs should not collide after fork composition"
    );
}

#[test]
fn bounded_choices_stay_in_range_and_report_evidence() {
    let mut rng = DeterministicRng::with_stream(7, "selector:bounded");
    for upper in [1_usize, 2, 3, 17, 1024] {
        let chosen = rng
            .choose_index(upper)
            .expect("positive upper bound should choose an index");
        assert!(
            chosen < upper,
            "chosen index {chosen} should be inside 0..{upper}"
        );
    }
    assert_eq!(
        rng.choose_index(0),
        None,
        "zero upper bound should not choose an index"
    );
    assert_eq!(
        rng.evidence().algorithm,
        RngAlgorithm::Pcg64DxsmBlake3V2,
        "RNG evidence should expose the versioned algorithm"
    );
    assert_eq!(
        rng.evidence().algorithm.label(),
        "constraint-solver-pcg64dxsm-blake3-v2",
        "algorithm label should be stable for benchmark rows"
    );
}

#[test]
fn stochastic_selector_smoke_replays_by_seed_and_stable_ids() {
    let moves = vec![
        MoveKey::from("move:a"),
        MoveKey::from("move:b"),
        MoveKey::from("move:c"),
    ];
    let first = choose_moves(123, &moves);
    let replay = choose_moves(123, &moves);
    let different_seed = choose_moves(124, &moves);

    assert_eq!(
        first, replay,
        "same seed should replay the same selected move sequence"
    );
    assert_ne!(
        first, different_seed,
        "different seed should select a different move sequence for this fixture"
    );
}

fn draw_words(rng: &mut impl constraint_solver_core::ReproducibleRng, count: usize) -> Vec<u64> {
    std::iter::repeat_with(|| rng.next_u64())
        .take(count)
        .collect()
}

fn choose_moves(seed: u64, moves: &[MoveKey]) -> Vec<MoveKey> {
    let mut stable_moves = moves.to_vec();
    stable_moves.sort();
    let mut rng = DeterministicRng::with_stream(seed, "selector:stable-move-smoke");
    std::iter::repeat_with(|| {
        let index = rng
            .choose_index(stable_moves.len())
            .expect("fixture should provide selectable moves");
        stable_moves[index].clone()
    })
    .take(4)
    .collect()
}

const fn assert_send_sync<T: Send + Sync>() {}
