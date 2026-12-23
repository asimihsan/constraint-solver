// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! CLI benchmark command integration tests.

#![allow(
    clippy::expect_used,
    reason = "Integration tests should fail loudly when fixture setup or JSONL parsing breaks."
)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

#[path = "support/bench_fixtures.rs"]
mod bench_fixtures;

use bench_fixtures::{
    checked_claim_manifest, duplicate_manifest, quick_timeout_manifest, unchecked_manifest,
    wrong_objective_manifest,
};

#[test]
fn bench_command_writes_terminal_jsonl_for_smoke_manifest() {
    let output_path = temp_path("constraint-solver-bench-smoke.jsonl");
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/smoke.toml")
        .canonicalize()
        .expect("smoke manifest should exist");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&output_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let rows = read_jsonl(&output_path);
    assert_eq!(rows.len(), 23);
    assert!(rows.iter().all(|row| {
        row["terminal_schema"] == "constraint-solver-benchmark-terminal/v1"
            && row["terminal_state"] == "completed_checked"
            && row["coverage_status"] == "runnable_checked"
            && row["checker_status"] == "valid"
            && row["observed_status"] == row["expected_status"]
            && row["run"]["run_tier"] == "quick"
            && row["run"]["solver_version"].as_str().is_some()
            && row["run"]["command"]
                .as_str()
                .is_some_and(|command| command.contains("constraint-solver-cli bench"))
    }));
    assert!(rows.iter().all(|row| {
        row["expected_objective"].is_null()
            || row["observed_objective"] == row["expected_objective"]
    }));
    let case_ids = rows
        .iter()
        .map(|row| row["case_id"].as_str().expect("case_id should be a string"))
        .collect::<Vec<_>>();
    assert!(case_ids.contains(&"latin-square/3-fixed-first-row"));
    assert!(case_ids.contains(&"graph-coloring/triangle-2-colors-unsat"));
    assert!(case_ids.contains(&"pigeonhole/3-into-2-unsat"));
    assert!(case_ids.contains(&"candidate-selection/negative-cost"));
    assert!(case_ids.contains(&"candidate-selection/graph-coloring/conflict-graph"));
    assert!(case_ids.contains(&"diagram-synthetic/layout-label-placement"));
    assert!(case_ids.contains(&"network-allocation/routing-wavelength-assignment"));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let summary = stdout_summary(&output);
    assert_eq!(summary_count(&summary, "selected_rows"), 23);
    assert_eq!(summary_count(&summary, "valid_count"), 23);
    assert_eq!(summary_count(&summary, "optimal_or_proven_count"), 18);
    assert_eq!(summary_count(&summary, "useful_count"), 4);
    assert!(stdout.contains("\"staged_not_coverage\": 0"));
}

#[test]
fn bench_command_writes_event_jsonl_and_compact_log_for_lns_rows() {
    let terminal_path = temp_path("constraint-solver-bench-terminal-with-events.jsonl");
    let events_path = temp_path("constraint-solver-bench-events.jsonl");
    let log_path = temp_path("constraint-solver-bench-events.log");
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/smoke.toml")
        .canonicalize()
        .expect("smoke manifest should exist");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&terminal_path)
        .args(["--events-jsonl"])
        .arg(&events_path)
        .args(["--log"])
        .arg(&log_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let terminal_rows = read_jsonl(&terminal_path);
    let event_rows = read_jsonl(&events_path);
    let event_jsonl = fs::read_to_string(&events_path).expect("event JSONL should be readable");
    assert_eq!(
        terminal_rows.len(),
        23,
        "event artifacts should not change terminal benchmark rows"
    );
    assert!(
        event_rows.len() > terminal_rows.len(),
        "LNS rows should add event records beyond benchmark terminal rows"
    );
    let lns_events = event_rows
        .iter()
        .filter(|row| row["span"]["manifest_row"] == "diagram-synthetic/lns-shared-lane")
        .collect::<Vec<_>>();
    assert!(event_named(&lns_events, "benchmark"));
    assert!(event_named(&lns_events, "lns-run-summary"));
    assert!(event_named(&lns_events, "lns-iteration"));
    assert!(event_named(&lns_events, "lns-candidate"));
    assert!(lns_events.iter().all(|row| {
        row["span"]["seed"].as_u64().is_some()
            && row["span"]["model_id"] == "diagram-synthetic/lns-shared-lane"
            && row["span"]["run_tier"] == "quick"
    }));
    assert!(
        lns_events
            .iter()
            .any(|row| row["span"]["candidate_id"].as_str().is_some()),
        "candidate events should expose stable candidate IDs"
    );
    assert!(event_jsonl.contains("\"rejection-reason\""));

    let log = fs::read_to_string(log_path).expect("compact log should be readable");
    assert!(log.contains("benchmark phase=benchmark"));
    assert!(log.contains("lns.candidate phase=candidate.evaluation"));
    assert!(log.contains("candidate-id="));
    assert!(log.contains("neighborhood="));
    assert!(log.contains("rejection-reason="));
}

#[test]
fn bench_command_rejects_colliding_output_paths() {
    let output_path = temp_path("constraint-solver-bench-colliding-output.jsonl");
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/smoke.toml")
        .canonicalize()
        .expect("smoke manifest should exist");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&output_path)
        .args(["--events-jsonl"])
        .arg(&output_path)
        .output()
        .expect("benchmark command should run");

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("output paths must be distinct"));
}

#[test]
fn bench_command_writes_terminal_jsonl_for_large_manifest() {
    let output_path = temp_path("constraint-solver-bench-large.jsonl");
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/large.toml")
        .canonicalize()
        .expect("large manifest should exist");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(manifest_path)
        .args(["--tier", "large", "--jsonl"])
        .arg(&output_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let rows = read_jsonl(&output_path);
    assert_large_rows(&rows);
    assert_large_case_matrix(&rows);
    let summary = stdout_summary(&output);
    assert_large_summary(&summary);
}

#[test]
fn bench_command_rejects_duplicate_rows_before_writing_coverage() {
    let manifest_path = temp_path("constraint-solver-duplicate-manifest.toml");
    fs::write(&manifest_path, duplicate_manifest()).expect("manifest fixture should be writable");
    let output_path = temp_path("constraint-solver-duplicate-output.jsonl");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(&manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&output_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        !output.status.success(),
        "duplicate manifest should fail validation"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("duplicate benchmark case_id"));
    assert!(
        !output_path.exists(),
        "validation failure should not write terminal rows"
    );
}

#[test]
fn bench_command_rejects_quick_unchecked_rows_before_writing_jsonl() {
    let manifest_path = temp_path("constraint-solver-unchecked-manifest.toml");
    fs::write(&manifest_path, unchecked_manifest()).expect("manifest fixture should be writable");
    let output_path = temp_path("constraint-solver-unchecked-output.jsonl");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(&manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&output_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        !output.status.success(),
        "quick unchecked rows should fail policy"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("is unchecked"));
    assert!(
        !output_path.exists(),
        "policy failure should not write terminal rows"
    );
}

#[test]
fn bench_command_rejects_manifest_only_checked_coverage_claims() {
    let manifest_path = temp_path("constraint-solver-checked-claim-manifest.toml");
    fs::write(&manifest_path, checked_claim_manifest())
        .expect("manifest fixture should be writable");
    let output_path = temp_path("constraint-solver-checked-claim-output.jsonl");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(&manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&output_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        !output.status.success(),
        "runner should not manufacture checked coverage from manifest metadata"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("no registered benchmark runner"));
    assert!(
        !output_path.exists(),
        "checked-coverage policy failure should not write terminal rows"
    );
}

#[test]
fn bench_command_rejects_runtime_objective_policy_after_writing_evidence() {
    let manifest_path = temp_path("constraint-solver-wrong-objective-manifest.toml");
    fs::write(&manifest_path, wrong_objective_manifest())
        .expect("manifest fixture should be writable");
    let output_path = temp_path("constraint-solver-wrong-objective-output.jsonl");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(&manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&output_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        !output.status.success(),
        "runtime evidence mismatch should fail policy"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("observed objective Some(0)"));
    let rows = read_jsonl(&output_path);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["case_id"], "wrong-objective");
    assert_eq!(rows[0]["terminal_state"], "completed_checked");
    assert_eq!(rows[0]["checker_status"], "valid");
    assert_eq!(rows[0]["observed_objective"], Value::from(0_i64));
    assert_eq!(rows[0]["expected_objective"], Value::from(1_i64));
}

#[test]
fn bench_command_rejects_quick_expected_timeout_rows() {
    let manifest_path = temp_path("constraint-solver-quick-timeout-manifest.toml");
    fs::write(&manifest_path, quick_timeout_manifest())
        .expect("manifest fixture should be writable");
    let output_path = temp_path("constraint-solver-quick-timeout-output.jsonl");
    let output = Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
        .args(["bench"])
        .arg(&manifest_path)
        .args(["--tier", "quick", "--jsonl"])
        .arg(&output_path)
        .output()
        .expect("benchmark command should run");

    assert!(
        !output.status.success(),
        "quick expected-timeout rows should fail policy"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("ExpectedTimeout"));
    assert!(
        !output_path.exists(),
        "quick policy failure should not write terminal rows"
    );
}

fn read_jsonl(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .expect("jsonl output should be readable")
        .lines()
        .map(|line| serde_json::from_str(line).expect("terminal row should be JSON"))
        .collect()
}

fn stdout_summary(output: &std::process::Output) -> Value {
    serde_json::from_slice(&output.stdout).expect("benchmark summary should be JSON")
}

fn summary_count(summary: &Value, field: &str) -> u64 {
    summary[field]
        .as_u64()
        .expect("summary count should be an unsigned integer")
}

fn event_named(rows: &[&Value], event_name: &str) -> bool {
    rows.iter().any(|row| row["event_name"] == event_name)
}

fn summary_noncoverage_count(summary: &Value, field: &str) -> u64 {
    summary["non_coverage"][field]
        .as_u64()
        .expect("non-coverage count should be an unsigned integer")
}

fn terminal_state_count(rows: &[Value], terminal_state: &str) -> usize {
    rows.iter()
        .filter(|row| row["terminal_state"] == terminal_state)
        .count()
}

fn assert_large_rows(rows: &[Value]) {
    assert_eq!(
        rows.len(),
        18_usize,
        "large manifest should emit one terminal row for each selected case"
    );
    assert!(
        rows.iter().all(large_row_has_report_only_shape),
        "large rows should use the terminal schema, large tier, not-run checker status, and empty optional runtime metrics"
    );
    assert_large_timeout_budget_evidence(rows);
    assert_terminal_state_count(rows, "expected_timeout", 3_usize);
    assert_terminal_state_count(rows, "unsupported", 1_usize);
    assert_terminal_state_count(rows, "expected_failure", 1_usize);
    assert_terminal_state_count(rows, "importer_unavailable", 6_usize);
    assert_terminal_state_count(rows, "staged_not_coverage", 7_usize);
}

fn assert_large_case_matrix(rows: &[Value]) {
    let case_ids = rows
        .iter()
        .map(|row| row["case_id"].as_str().expect("case_id should be a string"))
        .collect::<Vec<_>>();
    assert_case_id_present(&case_ids, "finite-domain-cp/generated-grid-64");
    assert_case_id_present(&case_ids, "nqueens/generated/12-seed-8");
    assert_case_id_present(&case_ids, "dimacs-staged/graph-coloring/le450-15c");
    assert_case_id_present(&case_ids, "pigeonhole/generated/10-into-9-unsat");
    assert_case_id_present(&case_ids, "minizinc-staged/multi-knapsack/mknap1");
    assert_case_id_present(
        &case_ids,
        "diagram-synthetic/label-route-stress/expected-failure",
    );
    assert_case_id_present(&case_ids, "psplib-staged/rcpsp/j30-smoke");
    assert_case_id_present(&case_ids, "rwa-staged/nsfnet/two-wavelengths");
    assert_case_id_present(&case_ids, "ackley/generated/4d-seed-8");
}

fn assert_large_summary(summary: &Value) {
    assert_eq!(
        summary_count(summary, "selected_rows"),
        18_u64,
        "large summary should include every selected row"
    );
    assert_eq!(
        summary_count(summary, "solved_count"),
        0_u64,
        "large report-only rows should not inflate solved coverage"
    );
    assert_summary_noncoverage_count(summary, "expected_timeout", 3_u64);
    assert_summary_noncoverage_count(summary, "unsupported", 1_u64);
    assert_summary_noncoverage_count(summary, "expected_failure", 1_u64);
    assert_summary_noncoverage_count(summary, "importer_unavailable", 6_u64);
    assert_summary_noncoverage_count(summary, "staged_not_coverage", 7_u64);
}

fn large_row_has_report_only_shape(row: &Value) -> bool {
    row["terminal_schema"] == "constraint-solver-benchmark-terminal/v1"
        && row["run"]["run_tier"] == "large"
        && row["checker_status"] == "not-run"
        && row["timeout_ms"].as_u64().is_some()
        && row["budget"]["kind"].as_str().is_some()
        && row["time_to_first_feasible_ms"].is_null()
        && row["time_to_best_ms"].is_null()
        && row["deterministic_effort"].is_null()
        && row["memory_bytes"].is_null()
}

fn assert_large_timeout_budget_evidence(rows: &[Value]) {
    let cp_timeout = row_by_case(rows, "finite-domain-cp/generated-grid-64");
    assert_eq!(
        cp_timeout["timeout_ms"], 60000_u64,
        "large expected-timeout CP row should preserve its manifest timeout"
    );
    assert_eq!(
        cp_timeout["budget"],
        json!({"kind": "assignments", "limit": 1_000_000_u64}),
        "large expected-timeout CP row should preserve a typed budget"
    );

    let ackley_timeout = row_by_case(rows, "ackley/generated/4d-seed-8");
    assert_eq!(
        ackley_timeout["budget"],
        json!({"kind": "iterations", "limit": 250_000_u64}),
        "large Ackley timeout row should preserve an iteration budget"
    );
}

fn row_by_case<'rows>(rows: &'rows [Value], case_id: &str) -> &'rows Value {
    rows.iter()
        .find(|row| row["case_id"] == case_id)
        .expect("terminal row should include expected case")
}

fn assert_terminal_state_count(rows: &[Value], terminal_state: &str, expected: usize) {
    assert_eq!(
        terminal_state_count(rows, terminal_state),
        expected,
        "large terminal state count mismatch for {terminal_state}"
    );
}

fn assert_case_id_present(case_ids: &[&str], expected: &str) {
    assert!(
        case_ids.contains(&expected),
        "large benchmark matrix should include {expected}"
    );
}

fn assert_summary_noncoverage_count(summary: &Value, field: &str, expected: u64) {
    assert_eq!(
        summary_noncoverage_count(summary, field),
        expected,
        "large summary non-coverage count mismatch for {field}"
    );
}

fn temp_path(name: &str) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time should be after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("{unique}-{name}"))
}
