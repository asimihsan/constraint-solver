// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Command-line interface for Constraint Solver.

mod benchmark;
mod dirichlet_ts_tuning;
mod policy_comparison;

use std::{
    env,
    ffi::OsString,
    io::{self, Write as _},
    process::ExitCode,
};

use thiserror::Error;

use constraint_solver_core::SearchReport;

#[derive(Debug, Error)]
enum CliError {
    #[error("usage: constraint-solver-cli <{}>", usage_options())]
    MissingProofName,
    #[error("expected exactly one proof name")]
    TooManyArguments,
    #[error("unknown proof name: {0}")]
    UnknownProofName(String),
    #[error("proof name must be valid UTF-8")]
    InvalidUtf8,
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Benchmark(#[from] benchmark::BenchmarkError),
    #[error(transparent)]
    PolicyComparison(#[from] policy_comparison::PolicyComparisonError),
}

fn main() -> ExitCode {
    match run(env::args_os().skip(1)) {
        Ok(command) => match command {
            CommandOutput::ProofReports(reports) => match write_reports(&reports) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    write_error(&error);
                    ExitCode::FAILURE
                }
            },
            CommandOutput::Benchmark => ExitCode::SUCCESS,
        },
        Err(error) => {
            write_error(&error);
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug)]
enum CommandOutput {
    ProofReports(Vec<SearchReport>),
    Benchmark,
}

/// Argument-taking subcommands, the single authority for their names.
///
/// The usage string and dispatch both derive from [`Self::ALL`], so adding a
/// variant cannot leave either stale.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CliCommand {
    Bench,
    BenchProfileMetadata,
    CompareOperatorPolicies,
    SyntheticUcbDiagnostics,
    TuneUcbTrial,
    TuneDirichletTsTrial,
}

impl CliCommand {
    const ALL: [Self; 6] = [
        Self::Bench,
        Self::BenchProfileMetadata,
        Self::CompareOperatorPolicies,
        Self::SyntheticUcbDiagnostics,
        Self::TuneUcbTrial,
        Self::TuneDirichletTsTrial,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Bench => "bench",
            Self::BenchProfileMetadata => "bench-profile-metadata",
            Self::CompareOperatorPolicies => "compare-operator-policies",
            Self::SyntheticUcbDiagnostics => "synthetic-ucb-diagnostics",
            Self::TuneUcbTrial => "tune-ucb-trial",
            Self::TuneDirichletTsTrial => "tune-dirichlet-ts-trial",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.name() == name)
    }

    fn dispatch(
        self,
        arguments: impl Iterator<Item = OsString>,
    ) -> Result<CommandOutput, CliError> {
        match self {
            Self::Bench => benchmark::run(arguments)?,
            Self::BenchProfileMetadata => benchmark::write_profile_metadata(arguments)?,
            Self::CompareOperatorPolicies => policy_comparison::run(arguments)?,
            Self::SyntheticUcbDiagnostics => policy_comparison::run_synthetic(arguments)?,
            Self::TuneUcbTrial => policy_comparison::run_tuning(arguments)?,
            Self::TuneDirichletTsTrial => dirichlet_ts_tuning::run(arguments)?,
        }
        Ok(CommandOutput::Benchmark)
    }
}

/// Proof fixture names accepted as bare commands; `reports_for` is the
/// matching dispatcher and a test holds the two in lockstep.
const PROOF_NAMES: [&str; 5] = [
    "ackley",
    "diagram-synthetic",
    "employee-scheduling",
    "nqueens",
    "all",
];

fn usage_options() -> String {
    PROOF_NAMES
        .into_iter()
        .chain(CliCommand::ALL.into_iter().map(CliCommand::name))
        .collect::<Vec<_>>()
        .join("|")
}

fn run(raw_args: impl IntoIterator<Item = OsString>) -> Result<CommandOutput, CliError> {
    let mut arguments = raw_args.into_iter();
    let Some(raw_command) = arguments.next() else {
        return Err(CliError::MissingProofName);
    };
    let command = raw_command
        .into_string()
        .map_err(|_invalid_name| CliError::InvalidUtf8)?;
    if let Some(subcommand) = CliCommand::from_name(&command) {
        return subcommand.dispatch(arguments);
    }
    if arguments.next().is_some() {
        return Err(CliError::TooManyArguments);
    }

    reports_for(&command).map(CommandOutput::ProofReports)
}

fn reports_for(proof_name: &str) -> Result<Vec<SearchReport>, CliError> {
    let reports = match proof_name {
        "ackley" => vec![constraint_solver_example_ackley::proof_report()],
        "diagram-synthetic" => vec![constraint_solver_example_diagram_synthetic::proof_report()],
        "employee-scheduling" => {
            vec![constraint_solver_example_employee_scheduling::proof_report()]
        }
        "nqueens" => vec![constraint_solver_example_nqueens::proof_report()],
        "all" => vec![
            constraint_solver_example_ackley::proof_report(),
            constraint_solver_example_diagram_synthetic::proof_report(),
            constraint_solver_example_employee_scheduling::proof_report(),
            constraint_solver_example_nqueens::proof_report(),
        ],
        other => return Err(CliError::UnknownProofName(other.to_owned())),
    };
    Ok(reports)
}

fn write_reports(reports: &[SearchReport]) -> Result<(), CliError> {
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();
    serde_json::to_writer_pretty(&mut stdout_lock, reports)?;
    writeln!(stdout_lock)?;
    Ok(())
}

fn write_error(error: &CliError) {
    let stderr = io::stderr();
    let mut stderr_lock = stderr.lock();
    match writeln!(stderr_lock, "error: {error}") {
        Ok(()) => {}
        Err(_write_error) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_one_named_proof() {
        let command = run([OsString::from("nqueens")]).expect("nqueens proof should run");
        let CommandOutput::ProofReports(reports) = command else {
            panic!("nqueens should render proof reports");
        };

        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].fixture, "nqueens-4-targeted");
    }

    #[test]
    fn renders_all_proofs() {
        let command = run([OsString::from("all")]).expect("all proofs should run");
        let CommandOutput::ProofReports(reports) = command else {
            panic!("all should render proof reports");
        };

        assert_eq!(reports.len(), 4);
    }

    #[test]
    fn requires_a_proof_name() {
        let error = run([]).expect_err("missing proof name should fail");

        assert!(matches!(error, CliError::MissingProofName));
    }

    #[test]
    fn rejects_extra_arguments() {
        let error = run([OsString::from("nqueens"), OsString::from("extra")])
            .expect_err("extra arguments should fail");

        assert!(matches!(error, CliError::TooManyArguments));
    }

    #[test]
    fn every_proof_name_resolves_and_usage_lists_every_command() {
        for name in PROOF_NAMES {
            assert!(
                reports_for(name).is_ok(),
                "PROOF_NAMES entry {name} must resolve in reports_for"
            );
        }
        let usage = usage_options();
        for name in PROOF_NAMES
            .into_iter()
            .chain(CliCommand::ALL.into_iter().map(CliCommand::name))
        {
            assert!(usage.contains(name), "usage must list {name}");
        }
    }
}
