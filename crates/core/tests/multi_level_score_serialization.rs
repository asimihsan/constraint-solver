// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Native canonical multi-level score serialization contract.

#[path = "support/multi_level_score_serialization.rs"]
mod fixture;

#[test]
fn canonical_two_and_three_level_score_bytes_are_stable() {
    let bytes = fixture::canonical_fixture_bytes();
    assert_eq!(bytes, fixture::CANONICAL_FIXTURE_BYTES);
}
