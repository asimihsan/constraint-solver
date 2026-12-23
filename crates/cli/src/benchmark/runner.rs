// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark manifest runner.

#![allow(
    clippy::field_scoped_visibility_modifiers,
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "The private CLI benchmark module shares typed runner requests with the command parser."
)]

use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use constraint_solver_core::observability::ScoreObservation;
use constraint_solver_core::{CheckerStatus, ProofStatus, RunMetadata};

use super::{
    BenchmarkError, BenchmarkManifest,
    families::{BenchmarkCaseOutcome, BenchmarkExecutionOptions, execute_case, runner_available},
    manifest::{BenchTier, BenchmarkCase, CoverageStatus, ExpectedStatus},
    observability::{
        BenchmarkObservabilityPaths, BenchmarkRuntimeObservability, create_output_writer,
    },
    record::{BenchmarkSummary, BenchmarkTerminalRecord, BenchmarkTerminalState, TERMINAL_SCHEMA},
};

pub(crate) struct BenchmarkRunRequest {
    pub(crate) manifest_path: PathBuf,
    pub(crate) tier: BenchTier,
    pub(crate) jsonl_path: PathBuf,
    pub(crate) observability_paths: BenchmarkObservabilityPaths,
}

pub(crate) fn run_manifest(request: BenchmarkRunRequest) -> Result<(), BenchmarkError> {
    let manifest_text = fs::read_to_string(&request.manifest_path)?;
    let manifest: BenchmarkManifest = toml::from_str(&manifest_text)?;
    manifest.validate().map_err(BenchmarkError::Validation)?;
    validate_selected_cases(&manifest, request.tier, &request.manifest_path)?;

    let command = command_label(&request);
    let mut observability = BenchmarkRuntimeObservability::new(&request.observability_paths)?;
    let execution_options = BenchmarkExecutionOptions::new(observability.is_enabled());
    let mut summary = BenchmarkSummary::default();
    let mut policy_failures = Vec::new();
    write_jsonl(
        &request.jsonl_path,
        manifest.cases_for_tier(request.tier),
        |case| {
            let started_at = Instant::now();
            let outcome = if case.coverage_status == CoverageStatus::RunnableChecked {
                execute_case(case, execution_options, &request.manifest_path)?
            } else {
                BenchmarkCaseOutcome::not_run(proof_status(case))
            };
            let record = terminal_record(
                &manifest,
                case,
                &command,
                &outcome,
                elapsed_ms(started_at.elapsed()),
            )?;
            extend_terminal_policy_failures(&record, &mut policy_failures);
            summary.observe(&record);
            if observability.is_enabled() {
                observability.observe_case(&record, &outcome)?;
            }
            Ok(record)
        },
    )?;
    observability.finish()?;
    write_summary(&summary)?;
    if policy_failures.is_empty() {
        Ok(())
    } else {
        Err(BenchmarkError::Policy(policy_failures.join("; ")))
    }
}

fn terminal_record(
    manifest: &BenchmarkManifest,
    case: &BenchmarkCase,
    command: &str,
    outcome: &BenchmarkCaseOutcome,
    elapsed_ms: u64,
) -> Result<BenchmarkTerminalRecord, BenchmarkError> {
    let terminal_state = terminal_state(case.coverage_status);
    let budget = super::manifest::BenchmarkBudgetRecord::from_manifest_label(&case.budget)
        .map_err(BenchmarkError::Validation)?;
    let run = RunMetadata::new(
        case.family.clone(),
        case.instance_id.clone(),
        case.case_id.clone(),
        case.seed,
        case.bench_tier.run_tier(),
    )
    .with_manifest_row(case.case_id.clone())
    .with_command(command.to_owned());
    Ok(BenchmarkTerminalRecord {
        terminal_schema: TERMINAL_SCHEMA,
        manifest_version: manifest.manifest_version,
        run,
        case_id: case.case_id.clone(),
        model_path: case.model_path.clone(),
        fixture_id: case.fixture_id.clone(),
        data_path: case.data_path.clone(),
        backend: case.backend.clone(),
        backend_config: case.backend_config.clone(),
        quality_tier: case.quality_tier.clone(),
        seed_control: case.seed_control,
        coverage_status: case.coverage_status,
        terminal_state,
        checker: case.checker.clone(),
        checker_status: outcome.checker_status,
        oracle_id: case.oracle_id.clone(),
        proof_id: case.proof_id.clone(),
        proof_status: outcome.proof_status,
        expected_status: case.expected_status,
        observed_status: outcome.observed_status,
        expected_objective: case.expected_objective,
        observed_objective: outcome.observed_objective,
        expected_bound: case.expected_bound,
        expected_gap: case.expected_gap,
        objective_sense: case.objective_sense,
        score_before: outcome.score_before.as_ref().map(ScoreObservation::from),
        score_after: outcome.score_after.as_ref().map(ScoreObservation::from),
        timeout_ms: case.timeout_ms,
        budget,
        elapsed_ms,
        time_to_first_feasible_ms: outcome.metrics.time_to_first_feasible_ms,
        time_to_best_ms: outcome.metrics.time_to_best_ms,
        deterministic_effort: outcome.metrics.deterministic_effort.clone(),
        memory_bytes: outcome.metrics.memory_bytes,
        public_suite: case.public_suite.clone(),
        blocked_on: case.blocked_on.clone(),
        skip_reason: case.skip_reason.clone(),
        candidate_replay: outcome.candidate_replay.clone(),
    })
}

const fn terminal_state(status: CoverageStatus) -> BenchmarkTerminalState {
    match status {
        CoverageStatus::RunnableChecked => BenchmarkTerminalState::CompletedChecked,
        CoverageStatus::RunnableUnchecked => BenchmarkTerminalState::Unchecked,
        CoverageStatus::ExpectedFailure => BenchmarkTerminalState::ExpectedFailure,
        CoverageStatus::ExpectedTimeout => BenchmarkTerminalState::ExpectedTimeout,
        CoverageStatus::Unsupported => BenchmarkTerminalState::Unsupported,
        CoverageStatus::ImporterUnavailable => BenchmarkTerminalState::ImporterUnavailable,
        CoverageStatus::Skipped => BenchmarkTerminalState::Skipped,
        CoverageStatus::StagedNotCoverage => BenchmarkTerminalState::StagedNotCoverage,
    }
}

fn proof_status(case: &BenchmarkCase) -> ProofStatus {
    if case.coverage_status == CoverageStatus::Unsupported
        || case.expected_status == ExpectedStatus::Unsupported
    {
        return ProofStatus::Unsupported;
    }
    ProofStatus::Unknown
}

fn write_jsonl<'case_row>(
    path: &Path,
    cases: impl Iterator<Item = &'case_row BenchmarkCase>,
    mut record_for_case: impl FnMut(&BenchmarkCase) -> Result<BenchmarkTerminalRecord, BenchmarkError>,
) -> Result<(), BenchmarkError> {
    let mut writer = create_output_writer(path)?;
    for case in cases {
        let record = record_for_case(case)?;
        serde_json::to_writer(&mut writer, &record)?;
        writeln!(writer)?;
    }
    writer.flush()?;
    Ok(())
}

fn write_summary(summary: &BenchmarkSummary) -> Result<(), BenchmarkError> {
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();
    serde_json::to_writer_pretty(&mut stdout_lock, summary)?;
    writeln!(stdout_lock)?;
    Ok(())
}

fn validate_selected_cases(
    manifest: &BenchmarkManifest,
    tier: BenchTier,
    manifest_path: &Path,
) -> Result<(), BenchmarkError> {
    let mut failures = Vec::new();
    let mut selected_count = 0_usize;
    for case in manifest.cases_for_tier(tier) {
        selected_count += 1_usize;
        if case.runnable && case.coverage_status != CoverageStatus::RunnableChecked {
            failures.push(format!(
                "{} is runnable without runnable_checked coverage status",
                case.case_id
            ));
        }
        if case.coverage_status == CoverageStatus::RunnableChecked && !runner_available(case) {
            failures.push(format!(
                "{} has no registered benchmark runner for fixture_id {:?}",
                case.case_id, case.fixture_id
            ));
        }
        if case.coverage_status == CoverageStatus::RunnableUnchecked {
            failures.push(format!("{} is unchecked", case.case_id));
        }
        if tier == BenchTier::Quick && !quick_status_allowed(case.coverage_status) {
            failures.push(format!(
                "{} has status {:?}, which is not allowed in quick benchmark smoke",
                case.case_id, case.coverage_status
            ));
        }
        if case.coverage_status == CoverageStatus::Skipped
            && case.skip_reason.as_deref().unwrap_or_default().is_empty()
        {
            failures.push(format!("{} skipped without skip_reason", case.case_id));
        }
    }
    if selected_count == 0_usize {
        failures.push(format!(
            "manifest {} has no {} rows",
            manifest_path.display(),
            tier.as_str()
        ));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(BenchmarkError::Policy(failures.join("; ")))
    }
}

const fn quick_status_allowed(status: CoverageStatus) -> bool {
    matches!(
        status,
        CoverageStatus::RunnableChecked
            | CoverageStatus::StagedNotCoverage
            | CoverageStatus::ImporterUnavailable
            | CoverageStatus::Unsupported
    )
}

fn extend_terminal_policy_failures(record: &BenchmarkTerminalRecord, failures: &mut Vec<String>) {
    if record.terminal_state != BenchmarkTerminalState::CompletedChecked {
        return;
    }
    if record.candidate_replay.is_none() && record.checker_status != CheckerStatus::Valid {
        failures.push(format!("{} did not pass its checker", record.case_id));
        return;
    }
    if record
        .observed_status
        .is_some_and(|observed| observed != record.expected_status)
    {
        failures.push(format!(
            "{} observed {:?}, expected {:?}",
            record.case_id, record.observed_status, record.expected_status
        ));
    }
    if let Some(expected_objective) = record.expected_objective
        && record.observed_objective != Some(expected_objective)
    {
        failures.push(format!(
            "{} observed objective {:?}, expected {expected_objective}",
            record.case_id, record.observed_objective
        ));
    }
    // Candidate replay execution validates the selected oracle separately.
    // A checked assignment does not certify the backend's rank or exhaustion claim.
    if record.candidate_replay.is_some() {
        return;
    }
    match record.expected_status {
        ExpectedStatus::Optimal if record.proof_status != ProofStatus::ProvenOptimal => {
            failures.push(format!("{} did not prove optimality", record.case_id));
        }
        ExpectedStatus::Infeasible if record.proof_status != ProofStatus::ProvenInfeasible => {
            failures.push(format!("{} did not prove infeasibility", record.case_id));
        }
        ExpectedStatus::Satisfiable
            if !matches!(
                record.proof_status,
                ProofStatus::Feasible | ProofStatus::ProvenOptimal
            ) =>
        {
            failures.push(format!("{} did not prove feasibility", record.case_id));
        }
        ExpectedStatus::Unsupported if record.proof_status != ProofStatus::Unsupported => {
            failures.push(format!("{} did not report unsupported", record.case_id));
        }
        ExpectedStatus::Optimal
        | ExpectedStatus::Infeasible
        | ExpectedStatus::Satisfiable
        | ExpectedStatus::Unsupported
        | ExpectedStatus::Unknown => {}
    }
}

fn elapsed_ms(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn command_label(request: &BenchmarkRunRequest) -> String {
    format!(
        "constraint-solver-cli bench {} --tier {} --jsonl {}",
        request.manifest_path.display(),
        request.tier.as_str(),
        request.jsonl_path.display()
    )
}
