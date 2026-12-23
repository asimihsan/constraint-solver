// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! `compare-operator-policies` subcommand plumbing.
//!
//! Parses the checked-in `constraint-solver-operator-policy-comparison/v1`
//! protocol, verifies its pinned context manifests exist on disk, delegates
//! the fixture-policy-seed matrix to `constraint-solver-policy-comparison`,
//! and emits the aggregated report as pretty JSON on stdout (plus optional
//! per-run JSONL).

#![allow(
    clippy::redundant_pub_crate,
    reason = "The private CLI comparison module shares typed command errors with main.rs."
)]

use std::{
    ffi::OsString,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use constraint_solver_core::UcbConfig;
use constraint_solver_policy_comparison::{
    ComparisonError, ComparisonProtocol, SyntheticRunConfig, SyntheticScenario, run_protocol,
    run_synthetic_scenario, run_ucb_tuning_trial,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub(crate) enum PolicyComparisonError {
    #[error(
        "usage: constraint-solver-cli compare-operator-policies <protocol.toml> [--jsonl <path>]"
    )]
    Usage,
    #[error(
        "usage: constraint-solver-cli tune-ucb-trial <protocol.toml> \
         --coefficient-ppm <u64> --cold-start-min-pulls <u64> \
         [--decay-half-life-decisions <u64>] [--epsilon-floor-per-mille <u64>]"
    )]
    TuningUsage,
    #[error("unknown tuning option: {0}")]
    UnknownTuningOption(String),
    #[error(
        "usage: constraint-solver-cli tune-dirichlet-ts-trial <protocol.toml> --cold-start-min-pulls <u64> [--decay-half-life-decisions <u64>]"
    )]
    DirichletTsTuningUsage,
    #[error(
        "usage: constraint-solver-cli synthetic-ucb-diagnostics [--scenario <label>|all] \
         [--decisions <u64>] [--seed <u64>] [--coefficient-ppm <u64>] \
         [--cold-start-min-pulls <u64>] [--decay-half-life-decisions <u64>] \
         [--epsilon-floor-per-mille <u64>]"
    )]
    SyntheticUsage,
    #[error("unknown synthetic scenario: {0}")]
    UnknownSyntheticScenario(String),
    #[error("tuning option {option} expects a positive integer in range, got {value:?}")]
    InvalidTuningValue { option: &'static str, value: String },
    #[error("comparison argument must be valid UTF-8")]
    InvalidUtf8,
    #[error("unknown comparison option: {0}")]
    UnknownOption(String),
    #[error("missing value for comparison option: {0}")]
    MissingOptionValue(String),
    #[error("context manifest {0} does not exist relative to the working directory")]
    MissingContextManifest(String),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Comparison(#[from] ComparisonError),
}

pub(crate) fn run(
    raw_args: impl IntoIterator<Item = OsString>,
) -> Result<(), PolicyComparisonError> {
    let command = CompareCommand::parse(raw_args)?;
    let protocol_text = fs::read_to_string(&command.protocol_path)?;
    let protocol: ComparisonProtocol = toml::from_str(&protocol_text)?;
    require_context_manifests(&protocol)?;
    let report = run_protocol(&protocol)?;
    if let Some(jsonl_path) = &command.jsonl_path {
        write_runs_jsonl(jsonl_path, &report.runs)?;
    }
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();
    serde_json::to_writer_pretty(&mut stdout_lock, &report)?;
    writeln!(stdout_lock)?;
    Ok(())
}

/// Runs one deterministic UCB tuning trial and prints its JSON report.
///
/// This is the per-trial objective an external Optuna study invokes; see
/// `tuning/tune_ucb.py`.
pub(crate) fn run_tuning(
    raw_args: impl IntoIterator<Item = OsString>,
) -> Result<(), PolicyComparisonError> {
    let command = TuningCommand::parse(raw_args)?;
    let protocol_text = fs::read_to_string(&command.protocol_path)?;
    let protocol: ComparisonProtocol = toml::from_str(&protocol_text)?;
    require_context_manifests(&protocol)?;
    let report = run_ucb_tuning_trial(&protocol, command.config)?;
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();
    serde_json::to_writer_pretty(&mut stdout_lock, &report)?;
    writeln!(stdout_lock)?;
    Ok(())
}

/// Runs the synthetic non-stationarity diagnostics and prints one JSON
/// array of per-scenario reports.
///
/// All diagnostic logic lives in `constraint-solver-policy-comparison`
/// (`run_synthetic_scenario`); this function only parses arguments and
/// prints.
pub(crate) fn run_synthetic(
    raw_args: impl IntoIterator<Item = OsString>,
) -> Result<(), PolicyComparisonError> {
    let command = SyntheticCommand::parse(raw_args)?;
    let mut reports = Vec::new();
    for scenario in command.scenarios {
        reports.push(run_synthetic_scenario(SyntheticRunConfig {
            scenario,
            decisions: command.decisions,
            seed: command.seed,
            ucb: command.config,
        })?);
    }
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();
    serde_json::to_writer_pretty(&mut stdout_lock, &reports)?;
    writeln!(stdout_lock)?;
    Ok(())
}

struct SyntheticCommand {
    scenarios: Vec<SyntheticScenario>,
    decisions: u64,
    seed: u64,
    config: UcbConfig,
}

impl SyntheticCommand {
    fn parse(raw_args: impl IntoIterator<Item = OsString>) -> Result<Self, PolicyComparisonError> {
        let mut args = raw_args.into_iter();
        let mut scenarios: Vec<SyntheticScenario> = SyntheticScenario::ALL.to_vec();
        let mut decisions = 600_u64;
        let mut seed = 7_u64;
        let mut config = UcbConfig::robust_default();
        while let Some(raw_option) = args.next() {
            let option = raw_option
                .into_string()
                .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
            let value = args
                .next()
                .ok_or_else(|| PolicyComparisonError::MissingOptionValue(option.clone()))?
                .into_string()
                .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
            match option.as_str() {
                "--scenario" => {
                    if value != "all" {
                        let scenario = SyntheticScenario::from_label(&value).ok_or_else(|| {
                            PolicyComparisonError::UnknownSyntheticScenario(value.clone())
                        })?;
                        scenarios = vec![scenario];
                    }
                }
                "--decisions" => decisions = parse_u64("--decisions", &value)?,
                "--seed" => seed = parse_u64("--seed", &value)?,
                "--coefficient-ppm" => {
                    config.coefficient_ppm = parse_u64("--coefficient-ppm", &value)?;
                }
                "--cold-start-min-pulls" => {
                    config.cold_start_min_pulls =
                        std::num::NonZeroU64::new(parse_u64("--cold-start-min-pulls", &value)?)
                            .ok_or(PolicyComparisonError::InvalidTuningValue {
                                option: "--cold-start-min-pulls",
                                value,
                            })?;
                }
                "--decay-half-life-decisions" => {
                    let parsed = parse_u64("--decay-half-life-decisions", &value)?;
                    config.decay_half_life_decisions =
                        Some(std::num::NonZeroU64::new(parsed).ok_or(
                            PolicyComparisonError::InvalidTuningValue {
                                option: "--decay-half-life-decisions",
                                value,
                            },
                        )?);
                }
                "--epsilon-floor-per-mille" => {
                    config.epsilon_floor_per_mille =
                        parse_u64("--epsilon-floor-per-mille", &value)?;
                }
                _other => return Err(PolicyComparisonError::SyntheticUsage),
            }
        }
        Ok(Self {
            scenarios,
            decisions,
            seed,
            config,
        })
    }
}

pub(crate) fn parse_u64(option: &'static str, value: &str) -> Result<u64, PolicyComparisonError> {
    value
        .parse::<u64>()
        .map_err(|_parse_error| PolicyComparisonError::InvalidTuningValue {
            option,
            value: value.to_owned(),
        })
}

struct TuningCommand {
    protocol_path: PathBuf,
    config: UcbConfig,
}

impl TuningCommand {
    fn parse(raw_args: impl IntoIterator<Item = OsString>) -> Result<Self, PolicyComparisonError> {
        let mut args = raw_args.into_iter();
        let Some(protocol_path) = args.next() else {
            return Err(PolicyComparisonError::TuningUsage);
        };
        let mut coefficient_ppm = None;
        let mut cold_start_min_pulls = None;
        let mut decay_half_life_decisions = None;
        let mut epsilon_floor_per_mille = None;
        while let Some(raw_option) = args.next() {
            let option = raw_option
                .into_string()
                .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
            let (target, option_name): (&mut Option<u64>, &'static str) = match option.as_str() {
                "--coefficient-ppm" => (&mut coefficient_ppm, "--coefficient-ppm"),
                "--cold-start-min-pulls" => (&mut cold_start_min_pulls, "--cold-start-min-pulls"),
                "--decay-half-life-decisions" => (
                    &mut decay_half_life_decisions,
                    "--decay-half-life-decisions",
                ),
                "--epsilon-floor-per-mille" => {
                    (&mut epsilon_floor_per_mille, "--epsilon-floor-per-mille")
                }
                other => {
                    return Err(PolicyComparisonError::UnknownTuningOption(other.to_owned()));
                }
            };
            let value = args
                .next()
                .ok_or_else(|| PolicyComparisonError::MissingOptionValue(option.clone()))?
                .into_string()
                .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
            let parsed = value.parse::<u64>().map_err(|_parse_error| {
                PolicyComparisonError::InvalidTuningValue {
                    option: option_name,
                    value: value.clone(),
                }
            })?;
            *target = Some(parsed);
        }
        let (Some(coefficient), Some(pulls)) = (coefficient_ppm, cold_start_min_pulls) else {
            return Err(PolicyComparisonError::TuningUsage);
        };
        let Some(nonzero_pulls) = std::num::NonZeroU64::new(pulls) else {
            return Err(PolicyComparisonError::InvalidTuningValue {
                option: "--cold-start-min-pulls",
                value: pulls.to_string(),
            });
        };
        // An explicit zero half-life is rejected rather than silently mapped
        // to "decay off": the off state is expressed by omitting the option.
        let half_life = match decay_half_life_decisions {
            None => None,
            Some(value) => match std::num::NonZeroU64::new(value) {
                Some(nonzero) => Some(nonzero),
                None => {
                    return Err(PolicyComparisonError::InvalidTuningValue {
                        option: "--decay-half-life-decisions",
                        value: value.to_string(),
                    });
                }
            },
        };
        Ok(Self {
            protocol_path: PathBuf::from(protocol_path),
            config: UcbConfig {
                coefficient_ppm: coefficient,
                cold_start_min_pulls: nonzero_pulls,
                decay_half_life_decisions: half_life,
                epsilon_floor_per_mille: epsilon_floor_per_mille.unwrap_or(0),
            },
        })
    }
}

fn require_context_manifests(protocol: &ComparisonProtocol) -> Result<(), PolicyComparisonError> {
    for manifest in &protocol.context_manifests {
        if !Path::new(manifest).is_file() {
            return Err(PolicyComparisonError::MissingContextManifest(
                manifest.clone(),
            ));
        }
    }
    Ok(())
}

fn write_runs_jsonl(
    path: &Path,
    runs: &[constraint_solver_policy_comparison::ComparisonRunRecord],
) -> Result<(), PolicyComparisonError> {
    let mut writer = io::BufWriter::new(fs::File::create(path)?);
    for run in runs {
        serde_json::to_writer(&mut writer, run)?;
        writeln!(writer)?;
    }
    writer.flush()?;
    Ok(())
}

struct CompareCommand {
    protocol_path: PathBuf,
    jsonl_path: Option<PathBuf>,
}

impl CompareCommand {
    fn parse(raw_args: impl IntoIterator<Item = OsString>) -> Result<Self, PolicyComparisonError> {
        let mut args = raw_args.into_iter();
        let Some(protocol_path) = args.next() else {
            return Err(PolicyComparisonError::Usage);
        };
        let mut jsonl_path = None;
        while let Some(raw_option) = args.next() {
            let option = raw_option
                .into_string()
                .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
            match option.as_str() {
                "--jsonl" => {
                    let value = args
                        .next()
                        .ok_or_else(|| {
                            PolicyComparisonError::MissingOptionValue("--jsonl".to_owned())
                        })?
                        .into_string()
                        .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
                    jsonl_path = Some(PathBuf::from(value));
                }
                other => return Err(PolicyComparisonError::UnknownOption(other.to_owned())),
            }
        }
        Ok(Self {
            protocol_path: PathBuf::from(protocol_path),
            jsonl_path,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<TuningCommand, PolicyComparisonError> {
        TuningCommand::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn tuning_parser_accepts_a_complete_invocation() {
        let command = parse(&[
            "protocol.toml",
            "--coefficient-ppm",
            "75000",
            "--cold-start-min-pulls",
            "2",
        ])
        .expect("complete invocation must parse");
        assert_eq!(command.config.coefficient_ppm, 75_000);
        assert_eq!(command.config.cold_start_min_pulls.get(), 2);
    }

    #[test]
    fn tuning_parser_rejects_missing_and_malformed_arguments() {
        assert!(matches!(
            parse(&[]),
            Err(PolicyComparisonError::TuningUsage)
        ));
        assert!(matches!(
            parse(&["protocol.toml", "--coefficient-ppm", "75000"]),
            Err(PolicyComparisonError::TuningUsage)
        ));
        assert!(matches!(
            parse(&["protocol.toml", "--coefficient-ppm"]),
            Err(PolicyComparisonError::MissingOptionValue(_))
        ));
        assert!(matches!(
            parse(&["protocol.toml", "--coefficient-ppm", "abc"]),
            Err(PolicyComparisonError::InvalidTuningValue { .. })
        ));
        assert!(matches!(
            parse(&["protocol.toml", "--mystery", "1"]),
            Err(PolicyComparisonError::UnknownTuningOption(_))
        ));
    }

    #[test]
    fn tuning_parser_accepts_and_validates_the_v2_knobs() {
        let command = parse(&[
            "protocol.toml",
            "--coefficient-ppm",
            "75000",
            "--cold-start-min-pulls",
            "2",
            "--decay-half-life-decisions",
            "329",
            "--epsilon-floor-per-mille",
            "20",
        ])
        .expect("v2 invocation must parse");
        assert_eq!(
            command
                .config
                .decay_half_life_decisions
                .map(std::num::NonZero::get),
            Some(329)
        );
        assert_eq!(command.config.epsilon_floor_per_mille, 20);

        let omitted = parse(&[
            "protocol.toml",
            "--coefficient-ppm",
            "75000",
            "--cold-start-min-pulls",
            "1",
        ])
        .expect("omitted knobs must parse");
        assert_eq!(omitted.config.decay_half_life_decisions, None);
        assert_eq!(omitted.config.epsilon_floor_per_mille, 0);

        assert!(matches!(
            parse(&[
                "protocol.toml",
                "--coefficient-ppm",
                "75000",
                "--cold-start-min-pulls",
                "1",
                "--decay-half-life-decisions",
                "0",
            ]),
            Err(PolicyComparisonError::InvalidTuningValue {
                option: "--decay-half-life-decisions",
                ..
            })
        ));
    }

    #[test]
    fn synthetic_parser_resolves_every_scenario_label_and_defaults() {
        for scenario in SyntheticScenario::ALL {
            let command = SyntheticCommand::parse(
                ["--scenario", scenario.label()].iter().map(OsString::from),
            )
            .expect("every canonical scenario label must parse");
            assert_eq!(command.scenarios, vec![scenario]);
        }
        let defaults = SyntheticCommand::parse(std::iter::empty::<OsString>())
            .expect("no-argument invocation must parse");
        assert_eq!(defaults.scenarios, SyntheticScenario::ALL.to_vec());
        assert_eq!(defaults.decisions, 600);
        assert_eq!(defaults.seed, 7);
        assert!(matches!(
            SyntheticCommand::parse(["--scenario", "mystery"].iter().map(OsString::from)),
            Err(PolicyComparisonError::UnknownSyntheticScenario(_))
        ));
    }

    #[test]
    fn tuning_parser_rejects_zero_cold_start_pulls() {
        assert!(matches!(
            parse(&[
                "protocol.toml",
                "--coefficient-ppm",
                "50000",
                "--cold-start-min-pulls",
                "0",
            ]),
            Err(PolicyComparisonError::InvalidTuningValue {
                option: "--cold-start-min-pulls",
                ..
            })
        ));
    }
}
