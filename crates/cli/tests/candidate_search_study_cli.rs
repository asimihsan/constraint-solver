// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Exercise native search-study admission and its separate evidence.

#![cfg(all(feature = "candidate-search-study", not(target_arch = "wasm32")))]
#![expect(
    clippy::expect_used,
    reason = "the study executable must emit the expected typed report"
)]

use std::{
    path::Path,
    process::{Command, Output},
};

use serde_json::{Value, json};

fn run(fixture: &str, options: &[&str]) -> Output {
    run_with_capacity(fixture, "2", options)
}

fn run_with_capacity(fixture: &str, capacity: &str, options: &[&str]) -> Output {
    let model = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../benchmarks/candidate-selection/replays")
        .join(fixture);
    Command::new(env!("CARGO_BIN_EXE_candidate-search-study"))
        .arg("--model")
        .arg(model)
        .args(["--capacity", capacity])
        .args(options)
        .output()
        .expect("run the actual native study executable")
}

#[test]
fn branching_arms_preserve_the_full_scored_single_result_and_check_the_first_leaf() {
    let fixture = "scored-late-tuple.json";
    let baseline = record(run_with_capacity(
        fixture,
        "1",
        &["--mechanism", "baseline", "--oracle-limit", "12"],
    ));
    for (mechanism, strategy) in [
        ("branching-canonical", "canonical"),
        ("branching-mrv", "minimum-remaining-values"),
        ("branching-effective-degree", "effective-degree"),
        (
            "branching-failure-weighted-degree",
            "failure-weighted-effective-degree",
        ),
    ] {
        let row = record(run_with_capacity(
            fixture,
            "1",
            &["--mechanism", mechanism, "--oracle-limit", "12"],
        ));
        assert_eq!(row["request"]["mechanism"], mechanism);
        assert_eq!(row["request"]["problem"], baseline["request"]["problem"]);
        assert_eq!(row["report"]["strategy"], strategy);
        assert_eq!(row["oracle_verification"], "exact-results");
        assert_eq!(
            row["report"]["traversal_work"]["completed_assignments"],
            12_u64
        );
        let proved = &row["report"]["proof"]["frontier_optimal"];
        assert_eq!(proved, &baseline["report"]["solutions"][0]);
        assert_ne!(
            row["report"]["first_feasible"]["assignment"],
            proved["assignment"]
        );
        let checks = row["assignment_checks"]
            .as_array()
            .expect("checked proof and diagnostic");
        assert_eq!(checks.len(), 2);
        assert!(checks.iter().all(|check| check["valid"] == true));
        assert_eq!(
            row["report"]["failure_weighting"].is_object(),
            mechanism == "branching-failure-weighted-degree"
        );
    }
}

#[test]
fn branching_refuses_bounded_and_multi_entry_requests() {
    let reason = "branching study requires an unbounded canonical single-result request";
    let fixture = "tiny-sat.json";
    for mechanism in [
        "branching-canonical",
        "branching-mrv",
        "branching-effective-degree",
        "branching-failure-weighted-degree",
    ] {
        require_refusal(run(fixture, &["--mechanism", mechanism]), reason);
        require_refusal(
            run_with_capacity(
                fixture,
                "1",
                &["--mechanism", mechanism, "--budget", "search-cycles:1"],
            ),
            reason,
        );
    }
}

fn record(output: Output) -> Value {
    assert!(
        output.status.success(),
        "study failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("one typed study output")
}

fn require_refusal(output: Output, reason: &str) {
    assert!(
        !output.status.success(),
        "study admitted a rejected request"
    );
    assert!(output.stdout.is_empty(), "a refusal must emit no study row");
    let diagnostic = String::from_utf8_lossy(&output.stderr);
    assert!(
        diagnostic.contains(reason),
        "unrelated refusal: {diagnostic}"
    );
}

#[test]
fn baseline_is_default_and_mac_checks_the_same_ordered_pool() {
    let baseline = record(run("tiny-sat.json", &["--oracle-limit", "4"]));
    let arc = record(run(
        "tiny-sat.json",
        &["--mechanism", "mac", "--oracle-limit", "4"],
    ));
    assert_eq!(
        baseline["request"]["mechanism"], "baseline",
        "default mechanism"
    );
    assert_eq!(arc["request"]["mechanism"], "mac", "explicit mechanism");
    assert_eq!(
        baseline["request"]["problem"], arc["request"]["problem"],
        "matched input"
    );
    assert_eq!(
        arc["request"]["provenance"]["fixture"], "tiny-sat",
        "capture identity"
    );
    assert_eq!(baseline["report"]["status"], "Optimal", "proved pool");
    assert_eq!(
        baseline["report"]["observed_solutions"], 3_u64,
        "real omitted assignment"
    );
    assert_eq!(
        baseline["report"]["solutions"], arc["report"]["solutions"],
        "canonical pool"
    );
    for result in [baseline, arc] {
        assert_eq!(
            result["oracle_verification"], "exact-results",
            "oracle checked both ranks"
        );
        let checks = result["assignment_checks"]
            .as_array()
            .expect("checks are structured");
        assert_eq!(checks.len(), 2, "each retained assignment was checked");
        assert!(
            checks.iter().all(|check| check["valid"] == true),
            "all assignments are valid"
        );
        assert!(
            result["solve_elapsed_ns"].is_u64(),
            "separate native timing sample"
        );
        assert!(
            result["report"].get("solve_elapsed_ns").is_none(),
            "deterministic projection"
        );
    }
}

#[test]
fn repeated_backend_calls_leave_the_deterministic_output_unchanged() {
    let once = record(run("tiny-sat.json", &["--oracle-limit", "4"]));
    let batch = record(run(
        "tiny-sat.json",
        &["--oracle-limit", "4", "--iterations", "7"],
    ));
    assert_eq!(once["request"]["iterations"], 1_u64, "default iteration");
    assert_eq!(
        batch["request"]["iterations"], 7_u64,
        "requested iterations"
    );
    for field in ["report", "assignment_checks", "oracle_verification"] {
        assert_eq!(once[field], batch[field], "same verified {field}");
    }
}

#[test]
fn split_budgets_retain_the_actual_terminating_dimension() {
    for (budget, split, dimension) in [
        (
            "split-search-cycles:1:100",
            json!({"branching": 1_u64, "propagation": 100_u64}),
            "Branching",
        ),
        (
            "split-search-cycles:100:1",
            json!({"branching": 100_u64, "propagation": 1_u64}),
            "Propagation",
        ),
    ] {
        let result = record(run(
            "tiny-sat.json",
            &[
                "--mechanism",
                "mac",
                "--budget",
                budget,
                "--oracle-limit",
                "4",
            ],
        ));
        assert_eq!(
            result["request"]["budget"],
            json!({"SearchCycleLimit": {"Split": split}}),
            "keep the typed request and both limit operands"
        );
        let evidence = result["report"]["evidence"]
            .as_array()
            .expect("typed evidence");
        assert!(
            evidence.iter().any(|event| {
                event["CandidateSelectionSearchTermination"]["disposition"]["Terminated"]
                    ["SearchCycleBudgetExhausted"]["exhausted"][dimension] == 1_u64
            }),
            "the exhausted {dimension} operand is retained: {evidence:?}"
        );
        assert_ne!(
            result["oracle_verification"], "exact-results",
            "true budget stop"
        );
    }
}

#[test]
fn refuses_invalid_arguments_and_models_before_producing_a_result() {
    require_refusal(
        run("tiny-sat.json", &["--iterations", "0"]),
        "invalid value for --iterations",
    );
    require_refusal(
        run("tiny-sat.json", &["--budget", "assignments:0"]),
        "invalid value for --budget",
    );
    require_refusal(
        run("tiny-sat.json", &["--mechanism", "auto"]),
        "invalid value for --mechanism",
    );
    require_refusal(
        run("tiny-sat.json", &["--capacity", "3"]),
        "appears more than once",
    );
    require_refusal(
        run("tiny-sat.json", &["--oracle-limit", "3"]),
        "exceeds oracle limit",
    );
    require_refusal(
        run("dangling-conflict.json", &[]),
        "cannot load study replay",
    );
}

#[test]
fn component_merge_replays_interleaved_components_against_the_same_build() {
    let fixture = "interleaved-components.json";
    let baseline = record(run(fixture, &["--oracle-limit", "8"]));
    let merged = record(run(
        fixture,
        &["--mechanism", "component-merge", "--oracle-limit", "8"],
    ));
    assert_eq!(merged["request"]["mechanism"], "component-merge");
    assert_eq!(baseline["request"]["problem"], merged["request"]["problem"]);
    assert_eq!(merged["oracle_verification"], "exact-results");
    assert_eq!(merged["report"]["stop"], "omitted_assignment");
    assert_eq!(merged["report"]["merge_work"]["heap_pops"], 3_u64);
    assert_eq!(
        merged["report"]["local_work"]
            .as_array()
            .expect("component traversal work")
            .len(),
        2
    );
    let solutions = baseline["report"]["solutions"]
        .as_array()
        .expect("ordinary ranked pool");
    let raw_assignments = solutions
        .iter()
        .map(|rank| &rank["assignment"])
        .collect::<Vec<_>>();
    assert_eq!(merged["report"]["assignments"], json!(raw_assignments));
    assert_eq!(merged["report"]["assignments"][1]["choices"]["i2"], "c1");
    assert_eq!(baseline["assignment_checks"], merged["assignment_checks"]);
}

#[test]
fn branch_and_bound_replays_late_tuple_improvement_and_retains_a_real_budget_stop() {
    let fixture = "scored-late-tuple.json";
    let baseline = record(run(fixture, &["--oracle-limit", "12"]));
    let pruned = record(run(
        fixture,
        &[
            "--mechanism",
            "scored-branch-and-bound",
            "--oracle-limit",
            "12",
        ],
    ));
    assert_eq!(pruned["request"]["mechanism"], "scored-branch-and-bound");
    assert_eq!(pruned["request"]["problem"], baseline["request"]["problem"]);
    assert_eq!(pruned["oracle_verification"], "exact-ranked-pool");
    assert_eq!(pruned["report"]["stop"], "RankBoundProved");
    assert_eq!(pruned["report"]["bound_work"]["pruned_subtrees"], 3_u64);
    assert_eq!(
        pruned["report"]["traversal_work"]["completed_assignments"],
        6_u64
    );
    assert_eq!(baseline["report"]["observed_solutions"], 12_u64);
    assert_eq!(
        pruned["report"]["solutions"],
        baseline["report"]["solutions"]
    );
    assert_eq!(pruned["assignment_checks"], baseline["assignment_checks"]);
    assert_eq!(
        pruned["report"]["solutions"][0]["assignment"]["choices"]["a"],
        "a1"
    );

    let interrupted = record(run(
        fixture,
        &[
            "--mechanism",
            "scored-branch-and-bound",
            "--oracle-limit",
            "12",
            "--budget",
            "assignments:2",
        ],
    ));
    assert_eq!(interrupted["oracle_verification"], "budget-stop-only");
    assert_eq!(
        interrupted["report"]["stop"],
        json!({"AssignmentBudgetExhausted": 2_u64})
    );
    assert_eq!(
        interrupted["report"]["traversal_work"]["completed_assignments"],
        2_u64
    );
    assert_eq!(
        interrupted["report"]["bound_work"]["pruned_subtrees"],
        0_u64
    );
}

#[test]
fn explicit_search_mechanisms_refuse_incompatible_replays() {
    require_refusal(
        run(
            "tiny-sat.json",
            &[
                "--mechanism",
                "component-merge",
                "--budget",
                "assignments:1",
            ],
        ),
        "component prefix study requires unbounded search",
    );
    require_refusal(
        run(
            "scored-late-tuple.json",
            &["--mechanism", "component-merge"],
        ),
        "component prefix study requires no objective terms",
    );
    require_refusal(
        run("tiny-sat.json", &["--mechanism", "scored-branch-and-bound"]),
        "rank study requires an encoded objective",
    );
}

#[test]
fn branch_and_bound_reports_each_real_cycle_limit() {
    for (budget, exhausted) in [
        ("search-cycles:1", json!({"Total": 1_u64})),
        ("split-search-cycles:1:100", json!({"Branching": 1_u64})),
        ("split-search-cycles:100:1", json!({"Propagation": 1_u64})),
    ] {
        let result = record(run(
            "scored-late-tuple.json",
            &[
                "--mechanism",
                "scored-branch-and-bound",
                "--oracle-limit",
                "12",
                "--budget",
                budget,
            ],
        ));
        assert_eq!(result["oracle_verification"], "budget-stop-only");
        assert_eq!(
            result["report"]["stop"],
            json!({"SearchCycleBudgetExhausted": exhausted})
        );
    }
}
