// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! `tune-dirichlet-ts-trial` subcommand plumbing.
//!
//! One deterministic `dirichlet-ts/v1` tuning trial over a comparison
//! protocol's fixture-seed matrix, emitting the JSON trial report on stdout.
//! Thompson sampling is intrinsically randomized, so the only knobs are the
//! forced cold-start floor and the shared decay half-life; see
//! `tuning/tune_dirichlet_ts.py`.

#![allow(
    clippy::redundant_pub_crate,
    reason = "The private CLI tuning module shares typed command errors with main.rs."
)]

use std::{
    ffi::OsString,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use constraint_solver_core::{DIRICHLET_TS_CLASS_COUNT, DirichletClassPriors, DirichletTsConfig};
use constraint_solver_policy_comparison::{
    ArchetypePriors, ComparisonProtocol, OperatorArchetype, run_dirichlet_ts_tuning_trial,
};

use crate::policy_comparison::{PolicyComparisonError, parse_u64};

/// Runs one deterministic `dirichlet-ts/v1` tuning trial and prints its report.
pub(crate) fn run(
    raw_args: impl IntoIterator<Item = OsString>,
) -> Result<(), PolicyComparisonError> {
    let command = DirichletTsTuningCommand::parse(raw_args)?;
    let protocol_text = fs::read_to_string(&command.protocol_path)?;
    let protocol: ComparisonProtocol = toml::from_str(&protocol_text)?;
    for manifest in &protocol.context_manifests {
        if !Path::new(manifest).is_file() {
            return Err(PolicyComparisonError::MissingContextManifest(
                manifest.clone(),
            ));
        }
    }
    let report =
        run_dirichlet_ts_tuning_trial(&protocol, &command.config, &command.archetype_priors)?;
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();
    serde_json::to_writer_pretty(&mut stdout_lock, &report)?;
    writeln!(stdout_lock)?;
    Ok(())
}

struct DirichletTsTuningCommand {
    protocol_path: PathBuf,
    config: DirichletTsConfig,
    /// The archetype prior surface under test.
    ///
    /// Compiled per-domain into a family-keyed table at run time; an omitted
    /// surface asserts nothing and is bit-identical to no priors, which is the
    /// study's control arm.
    archetype_priors: ArchetypePriors,
}

impl DirichletTsTuningCommand {
    fn parse(raw_args: impl IntoIterator<Item = OsString>) -> Result<Self, PolicyComparisonError> {
        let mut args = raw_args.into_iter();
        let Some(protocol_path) = args.next() else {
            return Err(PolicyComparisonError::DirichletTsTuningUsage);
        };
        let mut cold_start_min_pulls = None;
        let mut decay_half_life_decisions = None;
        let mut archetype_priors = ArchetypePriors::uniform();
        while let Some(raw_option) = args.next() {
            let option = raw_option
                .into_string()
                .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
            if option == "--archetype-prior" {
                archetype_priors = parse_archetype_prior(archetype_priors, &mut args)?;
                continue;
            }
            let (target, option_name): (&mut Option<u64>, &'static str) = match option.as_str() {
                "--cold-start-min-pulls" => (&mut cold_start_min_pulls, "--cold-start-min-pulls"),
                "--decay-half-life-decisions" => (
                    &mut decay_half_life_decisions,
                    "--decay-half-life-decisions",
                ),
                other => {
                    return Err(PolicyComparisonError::UnknownTuningOption(other.to_owned()));
                }
            };
            let value = args
                .next()
                .ok_or_else(|| PolicyComparisonError::MissingOptionValue(option.clone()))?
                .into_string()
                .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
            *target = Some(parse_u64(option_name, &value)?);
        }
        let Some(pulls) = cold_start_min_pulls else {
            return Err(PolicyComparisonError::DirichletTsTuningUsage);
        };
        let Some(nonzero_pulls) = std::num::NonZeroU64::new(pulls) else {
            return Err(PolicyComparisonError::InvalidTuningValue {
                option: "--cold-start-min-pulls",
                value: pulls.to_string(),
            });
        };
        // An explicit zero half-life is rejected rather than silently mapped to
        // "decay off": the off state is expressed by omitting the option.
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
            config: DirichletTsConfig {
                cold_start_min_pulls: nonzero_pulls,
                decay_half_life_decisions: half_life,
                // Left None deliberately: the study proposes an ARCHETYPE
                // surface, which only becomes a family-keyed table once the
                // running domain's operators are known. Setting it here would
                // hard-code one domain's family names into every trial.
                class_priors: None,
            },
            archetype_priors,
        })
    }
}

/// Parses `--archetype-prior <archetype> <c0,c1,...,c8>` into one archetype's
/// prior, in milli-counts.
///
/// The nine values are positional in the frozen class order, and out-of-range
/// values are rejected by `DirichletClassPriors::new` rather than clamped: a
/// study must not score a point the solver never ran.
fn parse_archetype_prior(
    surface: ArchetypePriors,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<ArchetypePriors, PolicyComparisonError> {
    let label = args
        .next()
        .ok_or_else(|| PolicyComparisonError::MissingOptionValue("--archetype-prior".to_owned()))?
        .into_string()
        .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;
    let archetype = OperatorArchetype::ALL
        .into_iter()
        .find(|candidate| candidate.label() == label)
        .ok_or_else(|| PolicyComparisonError::InvalidTuningValue {
            option: "--archetype-prior",
            value: label.clone(),
        })?;
    let raw_counts = args
        .next()
        .ok_or_else(|| PolicyComparisonError::MissingOptionValue("--archetype-prior".to_owned()))?
        .into_string()
        .map_err(|_invalid| PolicyComparisonError::InvalidUtf8)?;

    let mut milli = [0_u64; DIRICHLET_TS_CLASS_COUNT];
    let mut seen = 0_usize;
    for value in raw_counts.split(',') {
        if seen >= DIRICHLET_TS_CLASS_COUNT {
            return Err(PolicyComparisonError::InvalidTuningValue {
                option: "--archetype-prior",
                value: raw_counts.clone(),
            });
        }
        milli[seen] = parse_u64("--archetype-prior", value.trim())?;
        seen = seen.saturating_add(1);
    }
    if seen != DIRICHLET_TS_CLASS_COUNT {
        return Err(PolicyComparisonError::InvalidTuningValue {
            option: "--archetype-prior",
            value: raw_counts,
        });
    }
    let priors = DirichletClassPriors::new(milli).map_err(|_error| {
        PolicyComparisonError::InvalidTuningValue {
            option: "--archetype-prior",
            value: raw_counts,
        }
    })?;
    Ok(surface.with(archetype, priors))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<DirichletTsTuningCommand, PolicyComparisonError> {
        DirichletTsTuningCommand::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn parser_accepts_a_complete_invocation_and_optional_half_life() {
        let command = parse(&[
            "protocol.toml",
            "--cold-start-min-pulls",
            "2",
            "--decay-half-life-decisions",
            "512",
        ])
        .expect("complete invocation must parse");
        assert_eq!(command.config.cold_start_min_pulls.get(), 2);
        assert_eq!(
            command
                .config
                .decay_half_life_decisions
                .map(std::num::NonZero::get),
            Some(512)
        );

        let omitted = parse(&["protocol.toml", "--cold-start-min-pulls", "1"])
            .expect("omitted half-life must parse");
        assert_eq!(omitted.config.decay_half_life_decisions, None);
    }

    #[test]
    fn parser_accepts_an_archetype_surface_and_leaves_class_priors_unbound() {
        let command = parse(&[
            "protocol.toml",
            "--cold-start-min-pulls",
            "1",
            "--archetype-prior",
            "random",
            "250,0,0,0,0,0,0,0,0",
        ])
        .expect("an archetype surface must parse");

        assert_eq!(
            command
                .archetype_priors
                .get(OperatorArchetype::Random)
                .milli_counts()[0],
            250
        );
        assert!(
            command
                .archetype_priors
                .get(OperatorArchetype::Targeted)
                .asserts_nothing(),
            "an unnamed archetype must stay uniform"
        );
        assert!(
            command.config.class_priors.is_none(),
            "the surface must NOT be compiled into a family table at parse time: \
             the running domain's operators are not known yet"
        );
    }

    #[test]
    fn parser_rejects_an_omitted_surface_as_asserting_nothing() {
        let command = parse(&["protocol.toml", "--cold-start-min-pulls", "1"])
            .expect("an omitted surface must parse");
        assert!(
            command.archetype_priors.asserts_nothing(),
            "the study's control arm must assert nothing"
        );
    }

    #[test]
    fn parser_rejects_malformed_archetype_surfaces() {
        for bad in [
            vec![
                "protocol.toml",
                "--cold-start-min-pulls",
                "1",
                "--archetype-prior",
                "mystery",
                "0,0,0,0,0,0,0,0,0",
            ],
            vec![
                "protocol.toml",
                "--cold-start-min-pulls",
                "1",
                "--archetype-prior",
                "random",
                "1,2,3",
            ],
            vec![
                "protocol.toml",
                "--cold-start-min-pulls",
                "1",
                "--archetype-prior",
                "random",
                "0,0,0,0,0,0,0,0,0,0",
            ],
            // Above MAX_PRIOR_MILLI_COUNTS: rejected, never clamped.
            vec![
                "protocol.toml",
                "--cold-start-min-pulls",
                "1",
                "--archetype-prior",
                "random",
                "1000001,0,0,0,0,0,0,0,0",
            ],
        ] {
            assert!(
                matches!(
                    parse(&bad),
                    Err(PolicyComparisonError::InvalidTuningValue {
                        option: "--archetype-prior",
                        ..
                    })
                ),
                "must reject {bad:?}"
            );
        }
    }

    #[test]
    fn parser_rejects_missing_and_malformed_arguments() {
        assert!(matches!(
            parse(&[]),
            Err(PolicyComparisonError::DirichletTsTuningUsage)
        ));
        assert!(matches!(
            parse(&["protocol.toml"]),
            Err(PolicyComparisonError::DirichletTsTuningUsage)
        ));
        assert!(matches!(
            parse(&["protocol.toml", "--cold-start-min-pulls", "0"]),
            Err(PolicyComparisonError::InvalidTuningValue {
                option: "--cold-start-min-pulls",
                ..
            })
        ));
        assert!(matches!(
            parse(&[
                "protocol.toml",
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
        assert!(matches!(
            parse(&["protocol.toml", "--mystery", "1"]),
            Err(PolicyComparisonError::UnknownTuningOption(_))
        ));
    }
}
