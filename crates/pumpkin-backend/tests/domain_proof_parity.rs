// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Native half of the shared domain-proof parity contract.

#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::expect_used, reason = "fixture assertions")]

#[path = "support/domain_proof_parity/mod.rs"]
mod fixture;

fn fixture_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn native_domain_proof_report_matches_pinned_semantic_bytes_and_sha256() {
    let actual = fixture::canonical_report_bytes();
    assert_eq!(
        actual,
        include_bytes!("fixtures/domain_proof_parity.json"),
        "regenerate the pinned report only after reviewing semantic changes"
    );
    assert_eq!(
        fixture::sha256_hex(&actual),
        include_str!("fixtures/domain_proof_parity.sha256").trim()
    );
}

#[test]
fn native_checkpoint_is_pinned_and_resumable() {
    fixture::assert_pinned_checkpoint_resumes();
    assert_eq!(
        fixture::pinned_checkpoint_bytes(),
        include_bytes!("fixtures/domain_proof_checkpoint.json")
    );
    assert_eq!(
        fixture::checkpoint_sha256_hex(),
        include_str!("fixtures/domain_proof_checkpoint.sha256").trim()
    );
}

#[test]
#[ignore = "explicit fixture maintenance only"]
fn regenerate_native_checkpoint_fixture() {
    std::fs::write(
        fixture_path("domain_proof_checkpoint.json"),
        fixture::tree::native_checkpoint_bytes(),
    )
    .expect("write native checkpoint fixture");
    std::fs::write(
        fixture_path("domain_proof_checkpoint.sha256"),
        format!(
            "{}\n",
            fixture::sha256_hex(&fixture::tree::native_checkpoint_bytes())
        ),
    )
    .expect("write native checkpoint digest");
}

#[test]
#[ignore = "explicit fixture maintenance only"]
fn regenerate_native_report_fixtures() {
    let report = fixture::canonical_report_bytes();
    let report_digest = fixture::sha256_hex(&report);
    std::fs::write(fixture_path("domain_proof_parity.json"), report)
        .expect("write parity report fixture");
    std::fs::write(
        fixture_path("domain_proof_parity.sha256"),
        format!("{report_digest}\n"),
    )
    .expect("write parity report digest");
}
