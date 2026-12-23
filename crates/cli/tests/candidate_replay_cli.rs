// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection replay through the existing benchmark command.

#![expect(
    clippy::expect_used,
    reason = "Failed fixture setup or JSONL decoding invalidates a CLI proof."
)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

const SMOKE_MANIFEST: &str =
    include_str!("../../../benchmarks/candidate-selection/replay-smoke.toml");
const SAT: &str = include_str!("../../../benchmarks/candidate-selection/replays/tiny-sat.json");
const UNSAT: &str = include_str!("../../../benchmarks/candidate-selection/replays/tiny-unsat.json");
const MALFORMED: &str =
    include_str!("../../../benchmarks/candidate-selection/replays/dangling-conflict.json");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after epoch");
        let dir = std::env::temp_dir().join(format!(
            "candidate-replay-{}-{}",
            std::process::id(),
            stamp.as_nanos()
        ));
        let replays = dir.join("replays");
        fs::create_dir_all(&replays).expect("fixture subdirectory");
        for (name, text) in [
            ("tiny-sat.json", SAT),
            ("tiny-unsat.json", UNSAT),
            ("dangling-conflict.json", MALFORMED),
        ] {
            fs::write(replays.join(name), text).expect("save replay fixture");
        }
        Self(dir)
    }

    fn run(&self, manifest: &str) -> Output {
        let manifest_path = self.0.join("manifest.toml");
        fs::write(&manifest_path, manifest).expect("save replay manifest");
        Command::new(env!("CARGO_BIN_EXE_constraint-solver-cli"))
            .current_dir(self.0.parent().unwrap_or_else(|| Path::new(".")))
            .arg("bench")
            .arg(manifest_path)
            .args(["--tier", "quick", "--jsonl"])
            .arg(self.0.join("output.jsonl"))
            .output()
            .expect("run the real benchmark binary")
    }

    fn rows(&self) -> Vec<Value> {
        fs::read_to_string(self.0.join("output.jsonl"))
            .expect("read benchmark output")
            .lines()
            .map(|line| serde_json::from_str(line).expect("valid JSONL record"))
            .collect()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

#[test]
fn benchmark_emits_checked_replays_from_paths_relative_to_the_manifest() {
    let scratch = Scratch::new();
    let output = scratch.run(SMOKE_MANIFEST);
    assert!(
        output.status.success(),
        "benchmark failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows = scratch.rows();
    assert_eq!(rows.len(), 5, "all typed replay cases should run");
    let row = |name| {
        rows.iter()
            .find(|row| row["case_id"] == name)
            .expect("case reached JSONL")
    };
    let full = row("candidate-replay/complete-prefix");
    assert_eq!(
        full["proof_status"], "proven-optimal",
        "oracle checked ordered top K"
    );
    assert_eq!(
        full["candidate_replay"]["report"]["returned_count"], 2_u64,
        "exact retained size"
    );
    assert_eq!(
        full["candidate_replay"]["oracle"], "exhaustive-result",
        "explicit oracle result"
    );
    let budget = row("candidate-replay/budget-prefix");
    assert_eq!(
        budget["budget"]["kind"], "search_cycles",
        "manifest records deterministic budget"
    );
    assert_eq!(
        budget["candidate_replay"]["oracle"], "canonical-budget-prefix",
        "partial result follows the exhaustive prefix"
    );
    let unsat = row("candidate-replay/infeasible");
    assert_eq!(
        unsat["proof_status"], "proven-infeasible",
        "the oracle independently covered UNSAT"
    );
    assert_eq!(
        unsat["candidate_replay"]["assignment_checks"],
        serde_json::json!([]),
        "UNSAT is not assignment validation"
    );
    let unsupported = row("candidate-replay/unsupported-budget");
    assert_eq!(
        unsupported["proof_status"], "unsupported",
        "typed preflight asserted"
    );
    assert_eq!(
        unsupported["candidate_replay"]["report"]["observed_solutions"], 0_u64,
        "no search leaves"
    );
}

#[test]
fn malformed_source_contracts_fail_before_solving() {
    let scratch = Scratch::new();
    let without_oracle: String = SMOKE_MANIFEST
        .lines()
        .filter(|line| {
            !line.starts_with("oracle_id") && !line.starts_with("oracle_assignment_limit")
        })
        .fold(String::new(), |mut manifest, line| {
            manifest.push_str(line);
            manifest.push('\n');
            manifest
        });
    let budget_start = SMOKE_MANIFEST
        .find(r#"case_id = "candidate-replay/budget-prefix""#)
        .expect("budget prefix exists in the fixture manifest");
    let (before_budget, budget_and_later) = SMOKE_MANIFEST.split_at(budget_start);
    let misclassified_budget = format!(
        "{before_budget}{}",
        budget_and_later.replacen(
            r#"coverage_role = ["correctness"]"#,
            r#"coverage_role = ["optimality"]"#,
            1
        )
    );
    for (manifest, diagnostic) in [
        (
            misclassified_budget,
            "claims optimality coverage with expected status Satisfiable",
        ),
        (
            SMOKE_MANIFEST.replacen("capacity = 2", "capacity = 0", 1),
            "nonzero",
        ),
        (
            SMOKE_MANIFEST.replacen(
                "backend = \"conflict-graph\"",
                "model_path = \"duplicate\"\nbackend = \"conflict-graph\"",
                1,
            ),
            "cannot combine",
        ),
        (
            SMOKE_MANIFEST.replacen(r#"backend = "conflict-graph""#, r#"backend = "small""#, 1),
            "uses Small as both backend and exhaustive oracle",
        ),
        (without_oracle, "needs an exhaustive oracle"),
        (
            SMOKE_MANIFEST.replacen("replays/tiny-sat.json", "replays/dangling-conflict.json", 1),
            "references missing candidate",
        ),
    ] {
        let output = scratch.run(&manifest);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "the invalid case unexpectedly ran for {diagnostic}"
        );
        assert!(
            stderr.contains(diagnostic),
            "missing diagnostic {diagnostic:?}: {stderr}"
        );
        if scratch.0.join("output.jsonl").exists() {
            assert!(
                scratch.rows().is_empty(),
                "the first rejected case produced no terminal solve"
            );
        }
    }
}
