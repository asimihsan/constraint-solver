// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Native canonical production-path pre-LNS parity contract.

#[path = "support/pre_lns_seed_parity.rs"]
mod fixture;
#[expect(dead_code, reason = "shared support exposes broader LNS fixtures")]
#[path = "support/lns_memory.rs"]
mod lns_memory_support;
#[path = "support/lns_multi_repair.rs"]
mod lns_multi_repair_support;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

#[test]
fn native_pre_lns_seed_bytes_match_the_cross_platform_golden() {
    insta::assert_snapshot!(
        "pre_lns_seed",
        snapshot_parity_support::pretty_json(&fixture::canonical_bytes())
    );
    assert_ne!(fixture::canonical_bytes(), Vec::<u8>::new());
    assert!(fixture::production_path_is_present());
}
