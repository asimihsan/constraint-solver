// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Ablation contract fixtures fail loudly when setup or schema assumptions are invalid."
)]
#![expect(
    clippy::duplicate_mod,
    reason = "Manifest smoke validation imports two corpus support modules that share an exhaustive-index helper."
)]

//! LNS ablation and usefulness baseline contract tests.

use std::time::Duration;

use constraint_solver_core::observability::ScoreObservation;
use constraint_solver_core::{
    AssignmentCheckReport, CandidateSelectionRepairBackend, CheckerContractId, CheckerStatus,
    CompletedLnsAblationRun, ConstraintBackend as _, ConstraintProblem as _, CpSolveBudget,
    EvaluatedScore, EvaluationStatus, LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION, LnsAblationBudgetId,
    LnsAblationComparison, LnsAblationMode, LnsAblationNeighborhoodSet, LnsAblationRunRecord,
    LnsDestroySizePolicy, LnsOptions, LnsProblem, LnsUsefulnessMetrics, ObservabilityMissingReason,
    ObservedValue, Ratio, ReversibleProblem, RunMetadata, RunTier, RuntimeMetrics, SearchBudget,
    SearchOptions, SmallCandidateSelectionBackend, SmallFiniteDomainBackend, check_cp_assignment,
    run_lns, run_search,
};

#[path = "support/normalized_score.rs"]
mod normalized_score_fixture;
use normalized_score_fixture::normalized_score;

#[expect(
    dead_code,
    unused_imports,
    reason = "Manifest smoke validation only needs fixture provider IDs from the shared support module."
)]
#[path = "support/diagram_layout.rs"]
mod diagram_layout;
#[path = "support/lns_ablation/manifest.rs"]
/// Manifest validation support for LNS ablation contract tests.
pub mod lns_ablation_manifest;
#[path = "support/lns_ablation.rs"]
/// Shared fixture support for LNS ablation contract tests.
pub mod lns_ablation_support;
#[expect(
    dead_code,
    unused_imports,
    reason = "Manifest smoke validation only needs fixture provider IDs from the shared support module."
)]
#[path = "support/network_allocation.rs"]
mod network_allocation;
#[path = "lns_ablation/objective_projection.rs"]
mod objective_projection;

use lns_ablation_support::{
    AllLaneSelector, FixedDestroySelector, LabelCandidateRepairProblem, LabelRepairSelector,
    LaneAblationProblem, LaneRepairBackend, SingleLaneSelector,
};

const SEEDS: [u64; 3] = [17, 29, 41];
const ITERATION_BUDGET: u64 = 3;
const FIXTURE: &str = "diagram-ablation-shared-lane";
const COMPARISON_BUDGET: &str = "budget:lns-ablation-quick-smoke-v1";
const UNSUPPORTED_TIME_BUDGET: &str = "budget:exact-cp-time-limit-unsupported";
const LANE_CHECKER: &str = "checker:diagram-ablation-lane-domain-v1";
const LABEL_CHECKER: &str = "checker:diagram-ablation-label-domain-v1";

#[test]
fn ablation_rows_compare_exact_local_and_cp_lns_modes_by_domain_score() {
    let mut rows = Vec::new();
    for seed in SEEDS {
        rows.push(exact_cp_row(seed));
        rows.push(local_search_row(seed));
        rows.push(lane_lns_row(
            seed,
            LnsAblationMode::CpLns {
                neighborhoods: LnsAblationNeighborhoodSet::One,
                destroy_size: None,
            },
            SingleLaneSelector::default(),
        ));
        rows.push(lane_lns_row(
            seed,
            LnsAblationMode::CpLns {
                neighborhoods: LnsAblationNeighborhoodSet::All,
                destroy_size: None,
            },
            AllLaneSelector::default(),
        ));
        rows.push(lane_lns_row(
            seed,
            LnsAblationMode::CpLns {
                neighborhoods: LnsAblationNeighborhoodSet::All,
                destroy_size: Some(LnsDestroySizePolicy::fixed(2)),
            },
            FixedDestroySelector::new(2),
        ));
        rows.push(unsupported_time_budget_row(seed));
    }

    let comparison = LnsAblationComparison::new(rows);

    assert_eq!(comparison.runs.len(), SEEDS.len() * 6);
    assert_seed_budget_and_checker_contracts(&comparison);
    assert_lns_metrics_present(&comparison);
    assert_domain_score_ranking_ignores_backend_estimates(&comparison);
    assert_invalid_rows_do_not_win_domain_score_ranking(&comparison);
    assert_unsupported_modes_are_capability_evidence(&comparison);
}

#[test]
fn candidate_selection_repair_smoke_ablation_keeps_domain_checker_authoritative() {
    let seed = 61;
    let mut problem = LabelCandidateRepairProblem::seeded();
    let mut selector = LabelRepairSelector::default();
    let backend = CandidateSelectionRepairBackend::new(SmallCandidateSelectionBackend);
    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(seed, 1).with_violation_limit(3),
    )
    .unwrap_or_else(|error| panic!("LNS run should succeed: {error}"));
    let final_check = problem.final_check();
    let runtime = runtime(seed);
    let row = LnsAblationRunRecord::completed(CompletedLnsAblationRun {
        run: run(seed, "candidate-selection-repair", &report.fixture),
        fixture: report.fixture.clone().into(),
        mode: LnsAblationMode::CpLns {
            neighborhoods: LnsAblationNeighborhoodSet::One,
            destroy_size: None,
        },
        budget_contract: COMPARISON_BUDGET.into(),
        checker_contract: LABEL_CHECKER.into(),
        checker_status: checker_status_for_check(&final_check),
        domain_score: LnsProblem::current_score(&problem),
        backend_estimate: LnsAblationRunRecord::backend_estimate_from_lns_report(&report),
        metrics: LnsUsefulnessMetrics::from_lns_report(&report, &runtime),
    });
    assert_eq!(row.schema_version, LNS_ABLATION_RUN_RECORD_SCHEMA_VERSION);

    assert!(
        final_check.valid,
        "checker failures: {:?}",
        final_check.failures
    );
    assert!(
        problem.scoped_checks().iter().all(|check| check.valid),
        "scoped repair checker failures: {:?}",
        problem.scoped_checks()
    );
    assert_eq!(row.checker_status, CheckerStatus::Valid);
    assert_eq!(reported_score(&row).score.values(), &[0, 2]);
    assert_eq!(
        row.metrics.repair_feasibility_rate,
        ObservedValue::reported(Ratio::new(1, 1))
    );
}

#[test]
fn lns_smoke_manifest_tracks_future_runner_inputs() {
    let manifest = include_str!("../../../benchmarks/lns-smoke.toml");

    for expected in [
        "diagram-synthetic/shared-lane",
        "diagram-synthetic/candidate-selection-repair",
        "employee-scheduling/week",
        "network-allocation/circuit-allocation-candidate-paths",
        "network-allocation/routing-wavelength-assignment",
        "diagram-layout/label-placement",
        "diagram-layout/orthogonal-routing",
    ] {
        assert!(
            manifest.contains(&format!("id = \"{expected}\"")),
            "manifest should stage {expected}"
        );
    }
    assert!(manifest.contains("congested-edge"));
    assert!(manifest.contains("overlapping-candidate-paths"));
    assert!(manifest.contains("overlapping-boxes"));
    assert!(manifest.contains("route-obstacles"));
    assert!(manifest.contains("seed_set = [17, 29, 41]"));
    lns_ablation_manifest::assert_references_real_generated_fixture_ids(manifest);
}

const fn checker_status_for_check(check: &AssignmentCheckReport) -> CheckerStatus {
    CheckerStatus::from_failure_count(check.failures.len())
}

fn checker_status_for_score(score: &EvaluatedScore) -> CheckerStatus {
    if score.status == EvaluationStatus::ModelFeasible {
        return CheckerStatus::Valid;
    }
    CheckerStatus::Invalid { failure_count: 1 }
}

fn exact_cp_row(seed: u64) -> LnsAblationRunRecord {
    let mut problem = LaneAblationProblem::seeded();
    let model = problem.cp_model();
    let backend = SmallFiniteDomainBackend;
    let report = backend.solve(&model, CpSolveBudget::assignment_limit(27));
    let Some(assignment) = report.assignment() else {
        panic!("exact CP should produce an assignment");
    };
    let check = check_cp_assignment(&model, assignment, "diagram-ablation-exact");
    assert!(check.valid, "checker failures: {:?}", check.failures);
    problem.apply_assignment(assignment);
    let score = ReversibleProblem::current_score(&problem);
    let runtime = runtime(seed);

    LnsAblationRunRecord::completed(CompletedLnsAblationRun {
        run: run(seed, "exact-cp", FIXTURE),
        fixture: FIXTURE.into(),
        mode: LnsAblationMode::ExactCpOnly,
        budget_contract: COMPARISON_BUDGET.into(),
        checker_contract: LANE_CHECKER.into(),
        checker_status: checker_status_for_check(&check),
        domain_score: score.clone(),
        backend_estimate: report.score().map_or(
            ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport),
            |backend_score| ObservedValue::reported(ScoreObservation::from(backend_score)),
        ),
        metrics: LnsUsefulnessMetrics::from_exact_score(Some(score), &runtime),
    })
}

fn local_search_row(seed: u64) -> LnsAblationRunRecord {
    let mut problem = LaneAblationProblem::seeded();
    let report = run_search(
        &mut problem,
        SearchBudget::iterations(seed, ITERATION_BUDGET).with_target_score(normalized_score(0, 0)),
        SearchOptions::default(),
    )
    .unwrap_or_else(|error| panic!("local search should succeed: {error}"));
    let runtime = runtime(seed);
    let score = ReversibleProblem::current_score(&problem);

    LnsAblationRunRecord::completed(CompletedLnsAblationRun {
        run: run(seed, "local-search", &report.fixture),
        fixture: report.fixture.clone().into(),
        mode: LnsAblationMode::LocalSearchOnly,
        budget_contract: COMPARISON_BUDGET.into(),
        checker_contract: LANE_CHECKER.into(),
        checker_status: checker_status_for_score(&score),
        domain_score: score,
        backend_estimate: ObservedValue::unavailable(ObservabilityMissingReason::NotApplicable),
        metrics: LnsUsefulnessMetrics::from_search_report(&report, &runtime),
    })
}

fn lane_lns_row<S>(seed: u64, mode: LnsAblationMode, mut selector: S) -> LnsAblationRunRecord
where
    S: constraint_solver_core::NeighborhoodSelector<LaneAblationProblem>,
{
    let mut problem = LaneAblationProblem::seeded();
    let backend = LaneRepairBackend;
    let report = run_lns(
        &mut problem,
        &mut selector,
        &backend,
        LnsOptions::synthetic(seed, ITERATION_BUDGET).with_violation_limit(3),
    )
    .unwrap_or_else(|error| panic!("LNS run should succeed: {error}"));
    let runtime = runtime(seed);
    let score = LnsProblem::current_score(&problem);

    LnsAblationRunRecord::completed(CompletedLnsAblationRun {
        run: run(seed, "cp-lns", &report.fixture),
        fixture: report.fixture.clone().into(),
        mode,
        budget_contract: COMPARISON_BUDGET.into(),
        checker_contract: LANE_CHECKER.into(),
        checker_status: checker_status_for_score(&score),
        domain_score: score,
        backend_estimate: LnsAblationRunRecord::backend_estimate_from_lns_report(&report),
        metrics: LnsUsefulnessMetrics::from_lns_report(&report, &runtime),
    })
}

fn unsupported_time_budget_row(seed: u64) -> LnsAblationRunRecord {
    let model = LaneAblationProblem::seeded().cp_model();
    let backend = SmallFiniteDomainBackend;
    let support =
        backend.support_report(&model, CpSolveBudget::time_limit(Duration::from_millis(1)));

    assert!(!support.supported, "time budgets should be unsupported");
    LnsAblationRunRecord::unsupported(
        run(seed, "exact-cp-time-budget", FIXTURE),
        FIXTURE,
        LnsAblationMode::ExactCpOnly,
        UNSUPPORTED_TIME_BUDGET,
        LANE_CHECKER,
        support,
    )
}

fn assert_seed_budget_and_checker_contracts(comparison: &LnsAblationComparison) {
    for row in &comparison.runs {
        assert!(
            SEEDS.contains(&row.run.seed),
            "row seed should come from the fixed smoke seed set"
        );
        if row.status == constraint_solver_core::LnsAblationRunStatus::Completed {
            assert_eq!(
                row.budget_contract,
                LnsAblationBudgetId::from(COMPARISON_BUDGET),
                "completed ablation rows should share one smoke budget contract"
            );
            assert_eq!(
                row.checker_status,
                CheckerStatus::Valid,
                "completed ablation rows should carry valid checker status"
            );
            assert!(
                !row.metrics.objective_over_time.is_empty(),
                "completed rows should expose objective-over-time"
            );
        }
    }
    for seed in SEEDS {
        let lane_rows = comparison
            .runs
            .iter()
            .filter(|row| row.fixture.as_str() == FIXTURE)
            .filter(|row| row.run.seed == seed)
            .filter(|row| row.status == constraint_solver_core::LnsAblationRunStatus::Completed)
            .collect::<Vec<_>>();
        assert_eq!(
            lane_rows.len(),
            5,
            "lane comparison should have five completed modes per seed"
        );
        assert!(
            lane_rows
                .iter()
                .all(|row| row.run.model_id == lane_rows[0].run.model_id),
            "same seed and fixture should keep one readable model ID across modes"
        );
        assert!(
            lane_rows
                .iter()
                .all(|row| row.checker_contract == CheckerContractId::from(LANE_CHECKER)),
            "lane comparison rows should share one checker contract"
        );
    }
}

fn assert_lns_metrics_present(comparison: &LnsAblationComparison) {
    let lns_rows = comparison
        .runs
        .iter()
        .filter(|row| matches!(row.mode, LnsAblationMode::CpLns { .. }))
        .collect::<Vec<_>>();
    assert!(!lns_rows.is_empty(), "expected LNS ablation rows");
    for row in lns_rows {
        assert_eq!(
            row.metrics.repair_feasibility_rate,
            ObservedValue::reported(Ratio::new(1, 1)),
            "LNS smoke rows should repair every selected neighborhood"
        );
        assert_eq!(
            row.metrics.neighborhood_hit_rate,
            ObservedValue::reported(Ratio::new(1, 1)),
            "LNS smoke rows should accept one candidate per selected neighborhood"
        );
        assert!(
            matches!(
                row.metrics.score_evaluation_throughput_per_second,
                ObservedValue::Reported(_)
            ),
            "LNS score throughput should be reported"
        );
    }
}

fn assert_domain_score_ranking_ignores_backend_estimates(comparison: &LnsAblationComparison) {
    let Some(best) = comparison
        .best_completed()
        .expect("fixture rows share one score schema")
    else {
        panic!("comparison should include completed rows");
    };
    assert_eq!(
        reported_score(best).status,
        EvaluationStatus::ModelFeasible,
        "best ablation row should be feasible by domain score"
    );
    assert_eq!(
        comparison
            .completed_by_domain_score()
            .expect("fixture rows share one score schema")
            .iter()
            .filter(|row| reported_score(row).status == EvaluationStatus::ModelFeasible)
            .count(),
        SEEDS.len() * 5,
        "all completed modes should reach a checked feasible score"
    );
    assert!(
        comparison.runs.iter().any(|row| {
            matches!(row.mode, LnsAblationMode::CpLns { .. })
                && matches!(
                    &row.backend_estimate,
                    ObservedValue::Reported(score) if score.values == [9, 99]
                )
                && reported_score(row).status == EvaluationStatus::ModelFeasible
        }),
        "at least one LNS row should have a bad backend estimate but good domain score"
    );
}

fn assert_invalid_rows_do_not_win_domain_score_ranking(comparison: &LnsAblationComparison) {
    let Some(completed_row) = comparison
        .runs
        .iter()
        .find(|row| row.status == constraint_solver_core::LnsAblationRunStatus::Completed)
    else {
        panic!("comparison should include completed rows");
    };
    let mut invalid_row = completed_row.clone();
    invalid_row.checker_status = CheckerStatus::Invalid { failure_count: 1 };
    invalid_row.domain_score = ObservedValue::reported(normalized_score(-1, -1));

    let invalid_only = LnsAblationComparison::new(vec![invalid_row.clone()]);
    assert!(
        invalid_only
            .best_completed()
            .expect("one score is schema-comparable")
            .is_none(),
        "invalid checked rows must not be ranked as useful"
    );

    let mut rows = comparison.runs.clone();
    rows.push(invalid_row);
    let mixed = LnsAblationComparison::new(rows);
    assert_eq!(
        mixed
            .best_completed()
            .expect("valid rows share one score schema")
            .map(|row| row.checker_status),
        Some(CheckerStatus::Valid),
        "valid checked rows should outrank invalid rows even with worse scores"
    );
}

fn assert_unsupported_modes_are_capability_evidence(comparison: &LnsAblationComparison) {
    let unsupported = comparison
        .runs
        .iter()
        .filter_map(|row| match &row.status {
            constraint_solver_core::LnsAblationRunStatus::Unsupported { support } => Some(support),
            constraint_solver_core::LnsAblationRunStatus::Completed
            | constraint_solver_core::LnsAblationRunStatus::NotApplicable { .. } => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        unsupported.len(),
        SEEDS.len(),
        "each seed should emit one unsupported capability row"
    );
    assert!(
        unsupported.iter().all(|support| !support.supported),
        "unsupported rows should carry failed capability reports"
    );
}

fn run(seed: u64, mode: &str, fixture: &str) -> RunMetadata {
    RunMetadata::new(
        "lns-ablation",
        fixture,
        format!("{fixture}/seed-{seed}"),
        seed,
        RunTier::Quick,
    )
    .with_manifest_row(format!("lns-smoke:{mode}"))
}

const fn runtime(_seed: u64) -> RuntimeMetrics {
    RuntimeMetrics::unavailable()
        .with_wall_time_ms(25)
        .with_time_to_first_feasible_ms(3)
        .with_time_to_best_ms(5)
}

fn reported_score(row: &LnsAblationRunRecord) -> &EvaluatedScore {
    let ObservedValue::Reported(score) = &row.domain_score else {
        panic!("row should contain a domain score");
    };
    score
}
