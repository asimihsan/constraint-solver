// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Pure comparison engine: runs the fixture-policy-seed matrix and aggregates.
//!
//! All aggregation is integer arithmetic. Scores collapse to one scalar as
//! `violations * 1_000_000 + objective`, preserving the lexicographic intent
//! for the Tier-A fixtures, whose objectives stay far below the violation
//! weight. Normalization reports per-mille ratios against the best policy on
//! the same fixture-seed cell.

use serde::Serialize;
use thiserror::Error;

use crate::PER_MILLE;
use crate::aggregate::{fixture_policy_summaries, macro_summaries};
use crate::dispatch::run_fixture_case;
use crate::protocol::{ComparisonFixture, ComparisonProtocol, GeneratorKind, ProtocolError};
use crate::{
    harness::{CaseRunOutcome, HarnessError},
    policy_choice::PolicyChoice,
};

/// Schema identifier stamped on emitted comparison reports.
pub const REPORT_SCHEMA: &str = "constraint-solver-operator-policy-comparison-report/v2";
/// Weight collapsing (violations, objective) into one comparable scalar.
const VIOLATION_WEIGHT: i64 = 1_000_000;

/// Typed failures while executing a comparison protocol.
#[derive(Debug, Error)]
pub enum ComparisonError {
    /// The protocol document failed validation.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    /// A protocol policy label did not resolve to a known policy.
    #[error("unknown policy label {label:?}")]
    UnknownPolicy {
        /// Offending label.
        label: String,
    },
    /// A fixture generator label did not resolve to a known generator.
    #[error("unknown generator label {label:?}")]
    UnknownGenerator {
        /// Offending label.
        label: String,
    },
    /// A tuning trial's UCB configuration failed the config-layer rules.
    #[error("tuning UCB config rejected: {source}")]
    InvalidTuningConfig {
        /// Underlying search-config validation failure.
        source: constraint_solver_core::LnsSearchConfigError,
    },
    /// A synthetic-diagnostics selector rejected its portfolio.
    #[error("synthetic diagnostics selector construction failed: {0}")]
    SyntheticSelector(#[from] constraint_solver_core::OperatorSelectionConfigError),
    /// A synthetic-diagnostics selection produced no operator evidence.
    #[error("synthetic diagnostics selection produced no operator evidence")]
    SyntheticEvidenceMissing,
    /// One fixture-policy-seed run failed.
    #[error("run {fixture}/{policy}/seed {seed} failed: {source}")]
    Run {
        /// Fixture identifier.
        fixture: String,
        /// Policy label.
        policy: String,
        /// Run seed.
        seed: u64,
        /// Underlying harness failure.
        source: HarnessError,
    },
}

/// One fixture-policy-seed run record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ComparisonRunRecord {
    /// Fixture identifier.
    pub fixture_id: String,
    /// Policy label.
    pub policy: String,
    /// Run seed.
    pub seed: u64,
    /// Scalarized score before search.
    pub seed_scalar: i64,
    /// Scalarized best score within budget.
    pub best_scalar: i64,
    /// Best violations level.
    pub best_violations: i64,
    /// Best objective level.
    pub best_objective: i64,
    /// Accepted iteration count.
    pub accepted_count: u64,
    /// Rejected iteration count.
    pub rejected_count: u64,
    /// Iterations executed.
    pub iterations_run: usize,
    /// Wall-clock runtime in microseconds.
    pub runtime_micros: u64,
}

/// Per fixture-policy aggregate over all seeds.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct FixturePolicySummary {
    /// Fixture identifier.
    pub fixture_id: String,
    /// Policy label.
    pub policy: String,
    /// Mean scalarized best score across seeds.
    pub mean_best_scalar: i64,
    /// Geometric mean of the per-seed per-mille ratios versus the per-cell
    /// best policy. Geometric because each seed's cell has its own
    /// reference; see [`crate::geomean`].
    pub geomean_normalized_per_mille: u64,
    /// Mean runtime in microseconds across seeds.
    pub mean_runtime_micros: u64,
    /// Number of aggregated runs.
    pub runs: u64,
}

/// Macro average of one policy across every fixture.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PolicyMacroSummary {
    /// Policy label.
    pub policy: String,
    /// Geometric mean of the per-fixture normalized ratios (macro average).
    ///
    /// Geometric, not arithmetic: the arithmetic mean of ratios is
    /// reference-dependent, so an unrelated policy joining the protocol
    /// could reorder the rest. See [`crate::geomean`].
    pub geomean_normalized_per_mille: u64,
    /// Mean of the per-fixture mean runtimes in microseconds.
    pub mean_runtime_micros: u64,
    /// Fixtures where this policy alone scored best.
    ///
    /// The average above cannot show its own distribution; these counts can. See
    /// [`crate::outcomes`] for why a policy claim should rest on them.
    pub fixtures_won: u64,
    /// Fixtures where this policy shared the best score.
    pub fixtures_tied: u64,
    /// Fixtures where some other policy scored strictly better.
    pub fixtures_lost: u64,
}

/// A run whose runtime exceeded the segmented-roulette same-cell baseline.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RuntimeRegression {
    /// Fixture identifier.
    pub fixture_id: String,
    /// Policy label.
    pub policy: String,
    /// Run seed.
    pub seed: u64,
    /// Offending runtime in microseconds.
    pub runtime_micros: u64,
    /// Same fixture-seed segmented-roulette runtime in microseconds.
    pub segmented_runtime_micros: u64,
}

/// Complete comparison report emitted by [`run_protocol`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ComparisonReport {
    /// Equals [`REPORT_SCHEMA`].
    pub report_schema: &'static str,
    /// Protocol schema the run executed.
    pub protocol_schema: String,
    /// Context manifests pinned by the protocol.
    pub context_manifests: Vec<String>,
    /// Every fixture-policy-seed run, in protocol order.
    pub runs: Vec<ComparisonRunRecord>,
    /// Per fixture-policy aggregates.
    pub per_fixture: Vec<FixturePolicySummary>,
    /// Macro averages per policy.
    pub macro_average: Vec<PolicyMacroSummary>,
    /// Runs exceeding the protocol's runtime regression threshold.
    pub runtime_regressions: Vec<RuntimeRegression>,
}

/// Runs a validated protocol matrix and aggregates its report.
pub fn run_protocol(protocol: &ComparisonProtocol) -> Result<ComparisonReport, ComparisonError> {
    protocol.validate()?;
    let mut runs = Vec::new();
    for fixture in &protocol.fixtures {
        let generator = GeneratorKind::from_label(&fixture.generator).ok_or_else(|| {
            ComparisonError::UnknownGenerator {
                label: fixture.generator.clone(),
            }
        })?;
        for policy_label in &protocol.policies {
            let policy = PolicyChoice::from_label(policy_label).ok_or_else(|| {
                ComparisonError::UnknownPolicy {
                    label: policy_label.clone(),
                }
            })?;
            for seed in &protocol.seeds {
                let outcome =
                    run_fixture_case(generator, fixture, policy, *seed).map_err(|source| {
                        ComparisonError::Run {
                            fixture: fixture.id.clone(),
                            policy: policy_label.clone(),
                            seed: *seed,
                            source,
                        }
                    })?;
                runs.push(run_record(fixture, policy, *seed, &outcome));
            }
        }
    }
    let per_fixture = fixture_policy_summaries(protocol, &runs);
    let macro_average = macro_summaries(protocol, &per_fixture);
    let runtime_regressions = runtime_regressions(&runs, protocol.runtime_regression_per_mille);
    Ok(ComparisonReport {
        report_schema: REPORT_SCHEMA,
        protocol_schema: protocol.protocol_schema.clone(),
        context_manifests: protocol.context_manifests.clone(),
        runs,
        per_fixture,
        macro_average,
        runtime_regressions,
    })
}

/// Collapses (violations, objective) score levels into one comparable
/// scalar: `violations * 1_000_000 + objective`. Shared by the comparison
/// report and the tuning objective.
pub fn scalar(levels: &[i64]) -> i64 {
    let violations = levels.first().copied().unwrap_or(0);
    let objective = levels.get(1).copied().unwrap_or(0);
    violations
        .saturating_mul(VIOLATION_WEIGHT)
        .saturating_add(objective)
}

fn run_record(
    fixture: &ComparisonFixture,
    policy: PolicyChoice,
    seed: u64,
    outcome: &CaseRunOutcome,
) -> ComparisonRunRecord {
    ComparisonRunRecord {
        fixture_id: fixture.id.clone(),
        policy: policy.label().to_owned(),
        seed,
        seed_scalar: scalar(&outcome.seed_score),
        best_scalar: scalar(&outcome.best_score),
        best_violations: outcome.best_score.first().copied().unwrap_or(0),
        best_objective: outcome.best_score.get(1).copied().unwrap_or(0),
        accepted_count: outcome.accepted_count,
        rejected_count: outcome.rejected_count,
        iterations_run: outcome.iterations_run,
        runtime_micros: outcome.runtime_micros,
    }
}

/// Runs whose runtime exceeded the same fixture-seed segmented-roulette
/// baseline by more than `threshold_per_mille`.
///
/// Compared within a cell, so the fixture and seed are held fixed and only the
/// policy varies. Segmented roulette never reports against itself.
fn runtime_regressions(
    runs: &[ComparisonRunRecord],
    threshold_per_mille: u64,
) -> Vec<RuntimeRegression> {
    let segmented_label = PolicyChoice::SegmentedRoulette.label();
    runs.iter()
        .filter(|run| run.policy != segmented_label)
        .filter_map(|run| {
            let baseline = runs.iter().find(|candidate| {
                candidate.policy == segmented_label
                    && candidate.fixture_id == run.fixture_id
                    && candidate.seed == run.seed
            })?;
            let limit = baseline
                .runtime_micros
                .saturating_mul(threshold_per_mille)
                .checked_div(PER_MILLE)?;
            (run.runtime_micros > limit).then(|| RuntimeRegression {
                fixture_id: run.fixture_id.clone(),
                policy: run.policy.clone(),
                seed: run.seed,
                runtime_micros: run.runtime_micros,
                segmented_runtime_micros: baseline.runtime_micros,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{PROTOCOL_SCHEMA, PROTOCOL_VERSION, REQUIRED_CONTEXT_MANIFESTS};

    #[test]
    fn scalar_weighs_violations_above_objective() {
        assert!(scalar(&[1, 0]) > scalar(&[0, 999_999]));
    }

    fn smoke_protocol() -> ComparisonProtocol {
        ComparisonProtocol {
            protocol_schema: PROTOCOL_SCHEMA.to_owned(),
            protocol_version: PROTOCOL_VERSION,
            policies: PolicyChoice::ALL
                .into_iter()
                .map(|policy| policy.label().to_owned())
                .collect(),
            seeds: vec![7, 17],
            context_manifests: REQUIRED_CONTEXT_MANIFESTS
                .into_iter()
                .map(str::to_owned)
                .collect(),
            runtime_regression_per_mille: 2000,
            fixtures: vec![ComparisonFixture {
                id: "smoke:node-overlap:n8".to_owned(),
                generator: "node-overlap-removal".to_owned(),
                instance_seed: 4242,
                size: 8,
                iterations: 6,
                attachment_per_mille: None,
            }],
        }
    }

    fn without_runtimes(report: &ComparisonReport) -> Vec<(String, String, u64, i64, i64)> {
        report
            .runs
            .iter()
            .map(|run| {
                (
                    run.fixture_id.clone(),
                    run.policy.clone(),
                    run.seed,
                    run.seed_scalar,
                    run.best_scalar,
                )
            })
            .collect()
    }

    #[test]
    fn protocol_runs_end_to_end_and_replays_identically() {
        let protocol = smoke_protocol();
        let Ok(first) = run_protocol(&protocol) else {
            panic!("smoke protocol must run");
        };
        let Ok(second) = run_protocol(&protocol) else {
            panic!("smoke protocol replay must run");
        };
        assert_eq!(first.runs.len(), 10, "1 fixture x 5 policies x 2 seeds");
        assert_eq!(without_runtimes(&first), without_runtimes(&second));
        assert!(
            first
                .runs
                .iter()
                .all(|run| run.best_scalar <= run.seed_scalar),
            "best score must never regress below the seed score"
        );
        assert_eq!(first.per_fixture.len(), 5);
        assert_eq!(first.macro_average.len(), 5);
    }

    #[test]
    fn unknown_generator_surfaces_its_typed_error() {
        let mut protocol = smoke_protocol();
        if let Some(fixture) = protocol.fixtures.first_mut() {
            fixture.generator = "mystery".to_owned();
        }
        let Err(error) = run_protocol(&protocol) else {
            panic!("unknown generator must fail");
        };
        assert!(matches!(
            error,
            ComparisonError::Protocol(ProtocolError::UnknownGenerator { .. })
        ));
    }
}
