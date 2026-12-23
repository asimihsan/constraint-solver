// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Native canonical objective-attribution evidence parity contract.

#[path = "support/objective_attribution_parity.rs"]
mod fixture;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

#[test]
fn native_objective_attribution_bytes_match_the_cross_platform_golden() {
    insta::assert_snapshot!(
        "objective_attribution",
        snapshot_parity_support::pretty_json(&fixture::canonical_bytes())
    );
    assert_ne!(fixture::canonical_bytes(), Vec::<u8>::new());
    assert!(fixture::ownership_cases_are_present());
}
