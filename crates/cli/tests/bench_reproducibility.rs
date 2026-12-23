// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark terminal-row reproducibility tests.

#![allow(
    clippy::expect_used,
    reason = "Integration tests should fail loudly when CLI setup or JSONL parsing breaks."
)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

#[test]
fn quick_benchmark_replays_stable_terminal_fields() {
    let manifest_path = temp_path("constraint-solver-bench-replay-manifest.toml");
    let first_path = temp_path("constraint-solver-bench-replay-first.jsonl");
    let second_path = temp_path("constraint-solver-bench-replay-second.jsonl");
    fs::write(&manifest_path, tiny_replay_manifest()).expect("manifest fixture should be writable");

    run_bench(&manifest_path, &first_path);
    run_bench(&manifest_path, &second_path);

    assert_eq!(
        normalized_rows(&first_path),
        normalized_rows(&second_path),
        "quick benchmark rows should replay after measured runtime fields are normalized"
    );
}

fn run_bench(manifest_path: &Path, output_path: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(output_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

const fn tiny_replay_manifest() -> &'static str {
    r#"
manifest_schema = "constraint-solver-benchmark-manifest/v1"
manifest_version = 1

[[cases]]
case_id = "replay/tiny-cp"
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
quality_tier = "unit"
coverage_status = "runnable_checked"
coverage_role = ["correctness", "optimality", "dx-pressure"]
baseline_tags = ["replay", "small-oracle"]
runnable = true
"#
}

fn normalized_rows(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .expect("jsonl output should be readable")
        .lines()
        .map(normalized_row)
        .collect()
}

fn normalized_row(line: &str) -> Value {
    let mut row: Value = serde_json::from_str(line).expect("terminal row should be JSON");
    remove_measured_runtime_fields(&mut row);
    row["run"]["command"] = Value::from("<normalized>");
    row
}

fn remove_measured_runtime_fields(row: &mut Value) {
    for field in [
        "elapsed_ms",
        "time_to_first_feasible_ms",
        "time_to_best_ms",
        "memory_bytes",
    ] {
        row.as_object_mut()
            .expect("terminal row should be an object")
            .remove(field);
    }
}

fn temp_path(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("{unique}-{name}"))
}
