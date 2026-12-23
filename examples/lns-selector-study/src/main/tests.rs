// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Bundle-level production verification laws.

use std::sync::atomic::{AtomicU64, Ordering};

use constraint_solver_example_lns_selector_study::manifest::FixtureManifest;
use constraint_solver_example_lns_selector_study::protocol::{
    ARMS, PROTOCOL_DOCUMENT, StudyProtocol,
};
use constraint_solver_example_lns_selector_study::report::{
    ROW_SCHEMA_VERSION, RunRow, StudyTerminal, render_report,
};
use constraint_solver_example_lns_selector_study::runner::run_full;
use constraint_solver_example_lns_selector_study::verification::recompute_initial_score;
use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _};

use super::{
    ARTIFACT_FILENAMES, ARTIFACT_SCHEMA_VERSION, ArtifactManifest, derive_pairwise,
    require_test_release, validate_artifact_bundle, verify_production_artifact_bundle, write_json,
    write_jsonl,
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);
const FIXTURES: [&str; 5] = [
    "q5",
    "sparse-er-24",
    "declared-nqueens-16",
    "clustered-rectangles",
    "two-week",
];

#[test]
#[expect(
    clippy::assertions_on_result_states,
    reason = "the assertion states the accepted profile boundary directly"
)]
fn only_the_specified_build_profile_can_execute() {
    assert!(require_test_release("test-release").is_ok());
    let error = require_test_release("debug")
        .expect_err("a debug binary must not publish study evidence")
        .to_string();
    assert!(
        error.contains("requires compile-time Cargo profile test-release"),
        "the rejection diagnoses the frozen profile boundary"
    );
}

#[test]
fn complete_bundle_is_parsed_recounted_replayed_and_rendered() {
    let protocol = StudyProtocol::load().expect("protocol is valid");
    let fixtures = FixtureManifest::realize();
    let rows = structurally_valid_matrix(&protocol, &fixtures);
    let replay: Vec<RunRow> = rows
        .iter()
        .filter(|row| row.search_seed == protocol.deterministic_slice.search_seed)
        .cloned()
        .collect();
    let directory = write_complete_bundle(&fixtures, &rows, &replay);
    validate_artifact_bundle(&directory).expect("complete structural bundle validates");
    std::fs::remove_dir_all(directory).expect("scratch bundle removes");
}

#[test]
#[ignore = "extended full-study production replay; select this test with --ignored under the test-release profile"]
fn production_bundle_rejects_a_row_copied_from_another_seed() {
    let protocol = StudyProtocol::load().expect("protocol is valid");
    let fixtures = FixtureManifest::realize();
    let mut rows = run_full(&protocol);
    let copied = rows
        .iter()
        .find(|row| row.fixture_id == "q5" && row.search_seed == 11 && row.arm_id == "RandomK")
        .expect("the matrix contains the copied source")
        .clone();
    let relabeled_rng = rows
        .iter()
        .find(|row| row.fixture_id == "q5" && row.search_seed == 12 && row.arm_id == "RandomK")
        .expect("the matrix contains the replacement target")
        .rng
        .clone();
    let target = rows
        .iter_mut()
        .find(|row| row.fixture_id == "q5" && row.search_seed == 12 && row.arm_id == "RandomK")
        .expect("the matrix contains the replacement target");
    *target = copied;
    target.search_seed = 12;
    target.rng = relabeled_rng;
    let replay: Vec<RunRow> = rows
        .iter()
        .filter(|row| row.search_seed == protocol.deterministic_slice.search_seed)
        .cloned()
        .collect();
    let directory = write_complete_bundle(&fixtures, &rows, &replay);
    let error = verify_production_artifact_bundle(&directory)
        .expect_err("a copied row must fail production bundle verification")
        .to_string();
    assert!(
        error.contains("production replay differs for q5, search seed 12, arm RandomK"),
        "the bundle rejection must diagnose the copied row operands: {error}",
    );
    std::fs::remove_dir_all(directory).expect("scratch bundle removes");
}

#[expect(
    clippy::create_dir,
    reason = "bundle conformance needs an isolated, loudly failing filesystem fixture"
)]
fn write_complete_bundle(
    fixtures: &FixtureManifest,
    rows: &[RunRow],
    replay: &[RunRow],
) -> std::path::PathBuf {
    let aggregates = derive_pairwise(rows).expect("structural full matrix recounts");
    let counter = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
    let directory = std::env::temp_dir().join(format!(
        "selector-study-bundle-{}-{counter}",
        std::process::id()
    ));
    std::fs::create_dir(&directory).expect("scratch bundle directory is exclusive");
    write_jsonl(&directory.join("raw-results.jsonl"), rows).expect("rows write");
    write_jsonl(&directory.join("replay-slice.jsonl"), replay).expect("replay writes");
    write_json(&directory.join("aggregates.json"), &aggregates).expect("aggregates write");
    write_json(&directory.join("fixture-manifest.json"), fixtures).expect("fixtures write");
    std::fs::write(directory.join("protocol.toml"), PROTOCOL_DOCUMENT).expect("protocol writes");
    std::fs::write(
        directory.join("report.md"),
        render_report(rows, &aggregates),
    )
    .expect("report writes");
    write_json(
        &directory.join("artifact-manifest.json"),
        &ArtifactManifest {
            schema_version: ARTIFACT_SCHEMA_VERSION,
            files: ARTIFACT_FILENAMES.map(str::to_owned).to_vec(),
            serialized_single_process: true,
            study_rows: rows.len(),
            replay_rows: replay.len(),
        },
    )
    .expect("artifact manifest writes");
    directory
}

/// A test-only structural oracle. Every row is built from its own search cell;
/// no terminal, score, fixture input, or RNG evidence is copied from seed 11.
fn structurally_valid_matrix(protocol: &StudyProtocol, fixtures: &FixtureManifest) -> Vec<RunRow> {
    let mut rows = Vec::with_capacity(1_300);
    for &search_seed in &protocol.search_seeds {
        for fixture in FIXTURES {
            for arm in ARMS {
                rows.push(structural_row(
                    protocol,
                    fixtures,
                    fixture,
                    search_seed,
                    arm,
                    None,
                ));
            }
            if fixture == "two-week" {
                rows.push(structural_row(
                    protocol,
                    fixtures,
                    fixture,
                    search_seed,
                    "RelatedWalk",
                    Some("unweighted-structural-mass"),
                ));
            }
        }
    }
    assert_eq!(rows.len(), 1_300, "the oracle must build the full matrix");
    rows
}

fn structural_row(
    protocol: &StudyProtocol,
    fixtures: &FixtureManifest,
    fixture: &str,
    search_seed: u64,
    arm: &str,
    ablation: Option<&str>,
) -> RunRow {
    let (instance_seed, start_seed) = fixture_seeds(fixture, search_seed)
        .expect("the test matrix lists every fixture explicitly");
    let inputs = fixtures
        .find(fixture, instance_seed, start_seed)
        .expect("every structural cell has readable fixture inputs");
    let initial = recompute_initial_score(&inputs).expect("retained inputs have a total score");
    let (generator, destroy_size, budget_iterations, acceptance_id) =
        configuration(fixture).expect("the test matrix lists every fixture explicitly");
    let target_reached = initial.violations == 0;
    let schedule = fixture == "two-week";
    let (terminal, terminal_iteration, target_iteration, passes) = if target_reached && !schedule {
        (
            StudyTerminal::TargetReached {
                budget_remaining: budget_iterations,
            },
            0,
            Some(0),
            0,
        )
    } else if schedule {
        (
            StudyTerminal::BudgetExhausted,
            budget_iterations,
            target_reached.then_some(0),
            budget_iterations,
        )
    } else {
        (
            StudyTerminal::ProposerExhausted {
                budget_remaining: budget_iterations,
            },
            0,
            None,
            0,
        )
    };
    RunRow {
        schema_version: ROW_SCHEMA_VERSION,
        protocol: protocol.clone(),
        fixture_id: fixture.to_owned(),
        generator_id: generator.to_owned(),
        instance_seed,
        start_seed,
        inputs,
        search_seed,
        arm_id: arm.to_owned(),
        ablation_id: ablation.map(str::to_owned),
        destroy_size,
        budget_iterations,
        acceptance_id: acceptance_id.to_owned(),
        terminal,
        terminal_iteration,
        target_iteration,
        initial_violations: initial.violations,
        initial_quality: initial.quality.clone(),
        best_violations: initial.violations,
        best_quality: initial.quality,
        decided: 0,
        passes,
        evaluations: 1,
        probes: 0,
        noops: 0,
        rng: DeterministicRng::new(search_seed).fork("search").evidence(),
        wall_time_ns: 0,
    }
}

fn fixture_seeds(fixture: &str, search_seed: u64) -> Option<(Option<u64>, Option<u64>)> {
    match fixture {
        "sparse-er-24" => Some((Some(10_000 + search_seed), None)),
        "declared-nqueens-16" => Some((None, Some(20_000 + search_seed))),
        "two-week" => Some((None, Some(30_000 + search_seed))),
        "q5" | "clustered-rectangles" => Some((None, None)),
        _ => None,
    }
}

fn configuration(fixture: &str) -> Option<(&'static str, usize, u64, &'static str)> {
    match fixture {
        "q5" => Some(("queen-graph-v1:side=5:colours=5", 2, 2_000, "greedy")),
        "sparse-er-24" => Some((
            "erdos-renyi-pair-order-v1:order=24:percent=25:colours=5",
            2,
            1_000,
            "greedy",
        )),
        "declared-nqueens-16" => Some(("declared-n-queens-v1:side=16", 2, 2_000, "greedy")),
        "clustered-rectangles" => Some((
            "clustered-rectangle-path-v1:lanes=6,6:width=4:height=4:gap=2",
            5,
            3_000,
            "greedy",
        )),
        "two-week" => Some((
            "two-week-employee-scheduling-v1",
            3,
            2_000,
            "late-acceptance-history-50",
        )),
        _ => None,
    }
}

#[path = "../build_profile.rs"]
mod build_profile;

#[test]
fn cargo_output_layouts_preserve_the_profile_boundary() {
    use std::path::Path;
    let package = "constraint-solver-example-lns-selector-study";
    for (output, expected) in [
        (
            "target/test-release/build/constraint-solver-example-lns-selector-study/abc123/out",
            Some("test-release"),
        ),
        (
            "intermediate/test-release/build/constraint-solver-example-lns-selector-study-abc123/out",
            Some("test-release"),
        ),
        (
            "target/release/build/constraint-solver-example-lns-selector-study/abc123/out",
            Some("release"),
        ),
        (
            "test-release/target/release/build/unrelated/abc123/out",
            None,
        ),
        (
            "target/test-release/build/constraint-solver-example-lns-selector-study/not-a-unit/out",
            None,
        ),
    ] {
        assert_eq!(
            build_profile::from_output_dir(Path::new(output), package).as_deref(),
            expected
        );
    }
}
