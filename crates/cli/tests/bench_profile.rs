// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! CLI benchmark profile metadata integration tests.

#![allow(
    clippy::expect_used,
    reason = "Integration tests should fail loudly when fixture setup or JSON parsing breaks."
)]

use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

#[test]
fn bench_profile_metadata_command_uses_typed_profile_rows() {
    let manifest_path = temp_path("constraint-solver-profile-manifest.toml");
    fs::write(&manifest_path, tiny_profile_manifest())
        .expect("manifest fixture should be writable");
    let terminal_path = temp_path("constraint-solver-profile-terminal.jsonl");
    let bench_output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(&manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&terminal_path)
        .output()
        .expect("benchmark command should run");
    assert!(
        bench_output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&bench_output.stdout),
        String::from_utf8_lossy(&bench_output.stderr)
    );

    let events_path = temp_path("constraint-solver-profile-events.jsonl");
    let log_path = temp_path("constraint-solver-profile-events.log");
    let time_path = temp_path("constraint-solver-profile-time.stderr");
    let summary_path = temp_path("constraint-solver-profile-summary.stdout");
    let metadata_path = temp_path("constraint-solver-profile-metadata.json");
    fs::write(&time_path, "1234 maximum resident set size\n")
        .expect("time fixture should be writable");
    fs::write(&summary_path, "{}\n").expect("summary fixture should be writable");
    let metadata_output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench-profile-metadata"])
        .arg(&manifest_path)
        .args(["--tier", "quick"])
        .args(["--terminal-jsonl"])
        .arg(&terminal_path)
        .args(["--events-jsonl"])
        .arg(&events_path)
        .args(["--log"])
        .arg(&log_path)
        .args(["--time-stderr"])
        .arg(&time_path)
        .args(["--summary-stdout"])
        .arg(&summary_path)
        .args(["--metadata-json"])
        .arg(&metadata_path)
        .args(["--allocator", "system"])
        .args(["--binary-size-bytes", "1775888"])
        .args(["--peak-rss-bytes", "4521984"])
        .output()
        .expect("profile metadata command should run");

    assert!(
        metadata_output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&metadata_output.stdout),
        String::from_utf8_lossy(&metadata_output.stderr)
    );
    let metadata: Value = serde_json::from_str(
        &fs::read_to_string(&metadata_path).expect("metadata should be readable"),
    )
    .expect("profile metadata should be JSON");
    assert_eq!(metadata["schema"], "constraint-solver-benchmark-profile/v1");
    assert_eq!(metadata["allocator"], "system");
    assert_eq!(metadata["tier"], "quick");
    assert_eq!(metadata["binary_size_bytes"], 1_775_888_u64);
    assert_eq!(metadata["peak_rss_bytes"], 4_521_984_u64);

    let profiles = metadata["profiles"]
        .as_array()
        .expect("profiles should be an array");
    assert_eq!(profiles.len(), 1);
    let profile = &profiles[0];
    assert_eq!(profile["kind"], "memory");
    assert_eq!(profile["manifest_row"], "finite-domain-cp/tiny-profile");
    assert_eq!(profile["run_tier"], "quick");
    assert_eq!(profile["backend"], "small-finite-domain");
    assert_eq!(profile["seed"], 0_u64);
    assert_eq!(profile["checker_status"], "valid");
    assert_eq!(profile["output_path"], time_path.display().to_string());
    assert_eq!(summary_field(profile, "peak-rss-bytes"), Some("4521984"));
    let terminal_label = terminal_path.display().to_string();
    assert_eq!(
        summary_field(profile, "terminal-jsonl"),
        Some(terminal_label.as_str())
    );
}

const fn tiny_profile_manifest() -> &'static str {
    r#"
manifest_schema = "constraint-solver-benchmark-manifest/v1"
manifest_version = 1

[[cases]]
case_id = "finite-domain-cp/tiny-profile"
family = "finite-domain-cp"
instance_id = "tiny-basics"
fixture_id = "quick:cp:tiny-basics"
backend = "small-finite-domain"
seed = 0
seed_control = "scripted-deterministic"
checker = "quick:cp-assignment-checker"
proof_id = "quick:small-exhaustive-cp"
expected_status = "optimal"
expected_objective = 0
objective_sense = "minimize"
timeout_ms = 1000
budget = "assignments:9"
bench_tier = "quick"
coverage_status = "runnable_checked"
coverage_role = ["correctness", "optimality", "efficiency"]
baseline_tags = ["smoke", "profile"]
runnable = true
"#
}

fn summary_field<'profile>(profile: &'profile Value, key: &str) -> Option<&'profile str> {
    profile["tool_summary_fields"]
        .as_array()?
        .iter()
        .find(|field| field["key"] == key)
        .and_then(|field| field["value"].as_str())
}

fn temp_path(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("{unique}-{name}"))
}
