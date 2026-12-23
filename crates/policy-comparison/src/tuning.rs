// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! UCB tuning-trial engine: one deterministic objective evaluation per
//! parameter point over a comparison protocol's fixture-seed matrix.
//!
//! An external tuner suggests `coefficient_ppm` and
//! `cold_start_min_pulls`, this engine runs the seeded UCB policy alone over
//! every fixture-seed cell, and the mean best scalar is the value to
//! minimize. Absolute scalars (`violations * 10^6 + objective`) are
//! comparable across trials because the protocol pins fixtures, seeds, and
//! budgets; no cross-policy normalization is needed for optimization.

use constraint_solver_core::{
    DirichletTsConfig, LnsSearchConfig, OperatorSelectionPolicy, UcbConfig,
};
use serde::Serialize;

use crate::archetype::OperatorArchetype;
use crate::archetype_priors::ArchetypePriors;
use crate::dispatch::{run_dirichlet_ts_fixture_tuning_case, run_tuning_case};
use crate::engine::{ComparisonError, scalar};
use crate::policy_choice::PolicyChoice;
use crate::protocol::{ComparisonProtocol, GeneratorKind};

/// Schema identifier stamped on emitted tuning-trial reports.
///
/// v2 adds the discounted-UCB knobs to the echoed parameter
/// point: `decay_half_life_decisions` (absent = decay off) and
/// `epsilon_floor_per_mille`.
pub const TUNING_TRIAL_SCHEMA: &str = "constraint-solver-ucb-tuning-trial/v2";

/// One fixture-seed run under the trial's UCB configuration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct UcbTuningRunRecord {
    /// Fixture identifier.
    pub fixture_id: String,
    /// Run seed.
    pub seed: u64,
    /// Scalarized best score within budget.
    pub best_scalar: i64,
    /// Wall-clock runtime in microseconds.
    pub runtime_micros: u64,
}

/// Per-fixture aggregate over all seeds.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct UcbTuningFixtureSummary {
    /// Fixture identifier.
    pub fixture_id: String,
    /// Mean scalarized best score across seeds.
    pub mean_best_scalar: i64,
    /// Number of aggregated runs.
    pub runs: u64,
}

/// Complete deterministic report for one tuning trial.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct UcbTuningTrialReport {
    /// Equals [`TUNING_TRIAL_SCHEMA`].
    pub report_schema: &'static str,
    /// Protocol schema the trial executed.
    pub protocol_schema: String,
    /// Trial exploration coefficient in parts per million.
    pub coefficient_ppm: u64,
    /// Trial forced-exploration pull threshold.
    pub cold_start_min_pulls: u64,
    /// Trial discounted-UCB half-life in decisions; `None` means decay off.
    pub decay_half_life_decisions: Option<u64>,
    /// Trial total epsilon exploration floor in per-mille.
    pub epsilon_floor_per_mille: u64,
    /// Every fixture-seed run, in protocol order.
    pub runs: Vec<UcbTuningRunRecord>,
    /// Per-fixture aggregates.
    pub per_fixture: Vec<UcbTuningFixtureSummary>,
    /// Objective value: mean best scalar over every run (minimize).
    pub mean_best_scalar: i64,
}

/// Runs one tuning trial: the seeded UCB policy with `config` over every
/// fixture-seed cell of a validated protocol.
pub fn run_ucb_tuning_trial(
    protocol: &ComparisonProtocol,
    config: UcbConfig,
) -> Result<UcbTuningTrialReport, ComparisonError> {
    protocol.validate()?;
    validate_tuning_config(config)?;
    let mut runs = Vec::new();
    for fixture in &protocol.fixtures {
        let generator = GeneratorKind::from_label(&fixture.generator).ok_or_else(|| {
            ComparisonError::UnknownGenerator {
                label: fixture.generator.clone(),
            }
        })?;
        for seed in &protocol.seeds {
            let outcome = run_tuning_case(generator, fixture, config, *seed).map_err(|source| {
                ComparisonError::Run {
                    fixture: fixture.id.clone(),
                    policy: PolicyChoice::Ucb.label().to_owned(),
                    seed: *seed,
                    source,
                }
            })?;
            runs.push(UcbTuningRunRecord {
                fixture_id: fixture.id.clone(),
                seed: *seed,
                best_scalar: scalar(&outcome.best_score),
                runtime_micros: outcome.runtime_micros,
            });
        }
    }
    let per_fixture = fixture_summaries(protocol, &runs);
    let mean_best_scalar = mean_over(&runs);
    Ok(UcbTuningTrialReport {
        report_schema: TUNING_TRIAL_SCHEMA,
        protocol_schema: protocol.protocol_schema.clone(),
        coefficient_ppm: config.coefficient_ppm,
        cold_start_min_pulls: config.cold_start_min_pulls.get(),
        decay_half_life_decisions: config
            .decay_half_life_decisions
            .map(std::num::NonZeroU64::get),
        epsilon_floor_per_mille: config.epsilon_floor_per_mille,
        runs,
        per_fixture,
        mean_best_scalar,
    })
}

/// Schema identifier stamped on emitted `dirichlet-ts/v1` tuning reports.
///
/// v2 echoes `archetype_priors_milli`. Bumped rather than added
/// silently: a v1 reader seeing a v2 report would ignore the surface and treat
/// trials run at different parameter points as comparable, which is precisely
/// the confusion the echo exists to prevent.
pub const DIRICHLET_TS_TUNING_TRIAL_SCHEMA: &str = "constraint-solver-dirichlet-ts-tuning-trial/v2";

/// Complete deterministic report for one `dirichlet-ts/v1` tuning trial.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DirichletTsTuningTrialReport {
    /// Equals [`DIRICHLET_TS_TUNING_TRIAL_SCHEMA`].
    pub report_schema: &'static str,
    /// Protocol schema the trial executed.
    pub protocol_schema: String,
    /// Trial forced cold-start pull threshold.
    pub cold_start_min_pulls: u64,
    /// The archetype prior surface this trial ran, in milli-counts, indexed by
    /// [`OperatorArchetype::ALL`] order then class order.
    ///
    /// Echoed back because a trial report that does not state its own parameter
    /// point cannot be replayed or audited, and the surface is compiled away
    /// into per-domain families before it reaches the solver -- so this is the
    /// only place the study's actual input survives.
    pub archetype_priors_milli: Vec<[u64; 9]>,
    /// Trial decay half-life in decisions; `None` means decay off.
    pub decay_half_life_decisions: Option<u64>,
    /// Every fixture-seed run, in protocol order.
    pub runs: Vec<UcbTuningRunRecord>,
    /// Per-fixture aggregates.
    pub per_fixture: Vec<UcbTuningFixtureSummary>,
    /// Objective value: mean best scalar over every run (minimize).
    pub mean_best_scalar: i64,
}

/// Runs one tuning trial: the `dirichlet-ts/v1` policy with `config` over every
/// fixture-seed cell of a validated protocol.
pub fn run_dirichlet_ts_tuning_trial(
    protocol: &ComparisonProtocol,
    config: &DirichletTsConfig,
    archetype_priors: &ArchetypePriors,
) -> Result<DirichletTsTuningTrialReport, ComparisonError> {
    protocol.validate()?;
    validate_dirichlet_ts_tuning_config(config)?;
    let mut runs = Vec::new();
    for fixture in &protocol.fixtures {
        let generator = GeneratorKind::from_label(&fixture.generator).ok_or_else(|| {
            ComparisonError::UnknownGenerator {
                label: fixture.generator.clone(),
            }
        })?;
        for seed in &protocol.seeds {
            let outcome = run_dirichlet_ts_fixture_tuning_case(
                generator,
                fixture,
                config,
                archetype_priors,
                *seed,
            )
            .map_err(|source| ComparisonError::Run {
                fixture: fixture.id.clone(),
                policy: PolicyChoice::DirichletTs.label().to_owned(),
                seed: *seed,
                source,
            })?;
            runs.push(UcbTuningRunRecord {
                fixture_id: fixture.id.clone(),
                seed: *seed,
                best_scalar: scalar(&outcome.best_score),
                runtime_micros: outcome.runtime_micros,
            });
        }
    }
    let per_fixture = fixture_summaries(protocol, &runs);
    let mean_best_scalar = mean_over(&runs);
    Ok(DirichletTsTuningTrialReport {
        report_schema: DIRICHLET_TS_TUNING_TRIAL_SCHEMA,
        protocol_schema: protocol.protocol_schema.clone(),
        cold_start_min_pulls: config.cold_start_min_pulls.get(),
        archetype_priors_milli: archetype_priors_echo(archetype_priors),
        decay_half_life_decisions: config
            .decay_half_life_decisions
            .map(std::num::NonZeroU64::get),
        runs,
        per_fixture,
        mean_best_scalar,
    })
}

/// The archetype surface as plain milli-counts, in canonical archetype order.
fn archetype_priors_echo(priors: &ArchetypePriors) -> Vec<[u64; 9]> {
    OperatorArchetype::ALL
        .into_iter()
        .map(|archetype| *priors.get(archetype).milli_counts())
        .collect()
}

/// Rejects `dirichlet-ts/v1` tuning points the config layer would reject at
/// deployment, using the real `LnsSearchConfig` rules rather than mirrored
/// constants.
fn validate_dirichlet_ts_tuning_config(config: &DirichletTsConfig) -> Result<(), ComparisonError> {
    let mut probe = LnsSearchConfig::synthetic(1, 1);
    probe.neighborhood.operator_selection = OperatorSelectionPolicy::DirichletTs {
        config: config.clone(),
    };
    match probe.validate() {
        Ok(_validated) => Ok(()),
        Err(source) => Err(ComparisonError::InvalidTuningConfig { source }),
    }
}

/// Rejects tuning points the config layer would reject at deployment time,
/// using the real `LnsSearchConfig` rules rather than mirrored constants, so
/// a study can never converge on an un-deployable configuration.
fn validate_tuning_config(config: UcbConfig) -> Result<(), ComparisonError> {
    let mut probe = LnsSearchConfig::synthetic(1, 1);
    probe.neighborhood.operator_selection = OperatorSelectionPolicy::Ucb { config };
    match probe.validate() {
        Ok(_validated) => Ok(()),
        Err(source) => Err(ComparisonError::InvalidTuningConfig { source }),
    }
}

fn fixture_summaries(
    protocol: &ComparisonProtocol,
    runs: &[UcbTuningRunRecord],
) -> Vec<UcbTuningFixtureSummary> {
    protocol
        .fixtures
        .iter()
        .filter_map(|fixture| {
            let cell: Vec<&UcbTuningRunRecord> = runs
                .iter()
                .filter(|run| run.fixture_id == fixture.id)
                .collect();
            if cell.is_empty() {
                return None;
            }
            let count = i64::try_from(cell.len()).unwrap_or(1);
            let total = cell
                .iter()
                .fold(0_i64, |sum, run| sum.saturating_add(run.best_scalar));
            Some(UcbTuningFixtureSummary {
                fixture_id: fixture.id.clone(),
                mean_best_scalar: mean_scalar(total, count),
                runs: u64::try_from(cell.len()).unwrap_or(1),
            })
        })
        .collect()
}

fn mean_over(runs: &[UcbTuningRunRecord]) -> i64 {
    let count = i64::try_from(runs.len()).unwrap_or(1).max(1);
    let total = runs
        .iter()
        .fold(0_i64, |sum, run| sum.saturating_add(run.best_scalar));
    mean_scalar(total, count)
}

fn mean_scalar(total: i64, count: i64) -> i64 {
    total.checked_div(count).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        ComparisonFixture, PROTOCOL_SCHEMA, PROTOCOL_VERSION, REQUIRED_CONTEXT_MANIFESTS,
    };
    use std::num::NonZeroU64;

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

    fn config(coefficient_ppm: u64, cold_start_min_pulls: u64) -> UcbConfig {
        UcbConfig {
            coefficient_ppm,
            cold_start_min_pulls: NonZeroU64::new(cold_start_min_pulls).unwrap_or(NonZeroU64::MIN),
            ..UcbConfig::robust_default()
        }
    }

    fn without_runtimes(report: &UcbTuningTrialReport) -> Vec<(String, u64, i64)> {
        report
            .runs
            .iter()
            .map(|run| (run.fixture_id.clone(), run.seed, run.best_scalar))
            .collect()
    }

    #[test]
    fn trial_replays_identically_and_echoes_its_parameters() {
        let protocol = smoke_protocol();
        let Ok(first) = run_ucb_tuning_trial(&protocol, config(75_000, 2)) else {
            panic!("smoke trial must run");
        };
        let Ok(second) = run_ucb_tuning_trial(&protocol, config(75_000, 2)) else {
            panic!("smoke trial replay must run");
        };
        assert_eq!(
            without_runtimes(&first),
            without_runtimes(&second),
            "same protocol and config must replay identical scores"
        );
        assert_eq!(
            first.mean_best_scalar, second.mean_best_scalar,
            "objective must replay exactly"
        );
        assert_eq!(first.report_schema, TUNING_TRIAL_SCHEMA);
        assert_eq!(first.coefficient_ppm, 75_000);
        assert_eq!(first.cold_start_min_pulls, 2);
        assert_eq!(first.runs.len(), 2, "1 fixture x 2 seeds");
        assert_eq!(first.per_fixture.len(), 1);
        assert_eq!(
            first.per_fixture[0].mean_best_scalar, first.mean_best_scalar,
            "single-fixture macro mean equals the fixture mean"
        );
    }

    #[test]
    fn checked_in_tuning_protocol_parses_and_validates() {
        let document = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../benchmarks/ucb-tuning-v1.toml"
        ));
        let Ok(protocol) = toml::from_str::<ComparisonProtocol>(document) else {
            panic!("benchmarks/ucb-tuning-v1.toml must parse as the v1 protocol");
        };
        assert_eq!(protocol.validate(), Ok(()));
        assert!(
            protocol
                .fixtures
                .iter()
                .all(|fixture| fixture.iterations == 2000),
            "tuning fixtures pin the 10x iteration budget"
        );
    }

    #[test]
    fn trial_rejects_out_of_range_tuning_points() {
        let protocol = smoke_protocol();
        let Err(error) = run_ucb_tuning_trial(&protocol, config(10_000_001, 1)) else {
            panic!("out-of-range coefficient must be rejected");
        };
        assert!(matches!(error, ComparisonError::InvalidTuningConfig { .. }));
        let Err(pulls_error) = run_ucb_tuning_trial(&protocol, config(50_000, 10_001)) else {
            panic!("out-of-range cold_start_min_pulls must be rejected");
        };
        assert!(matches!(
            pulls_error,
            ComparisonError::InvalidTuningConfig { .. }
        ));
    }

    #[test]
    fn trial_requires_a_valid_protocol() {
        let mut protocol = smoke_protocol();
        protocol.seeds.clear();
        let Err(error) = run_ucb_tuning_trial(&protocol, config(50_000, 1)) else {
            panic!("empty seeds must fail validation");
        };
        assert!(matches!(error, ComparisonError::Protocol(_)));
    }
}
