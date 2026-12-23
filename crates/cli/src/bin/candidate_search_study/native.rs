// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::{
    collections::BTreeMap,
    env,
    ffi::OsString,
    fs,
    io::{self, Write as _},
    num::NonZeroU64,
    path::PathBuf,
    process::ExitCode,
};

use constraint_solver_cli::{
    candidate_replay::{CandidateSelectionReplay, ReplayError},
    candidate_search_study::{CandidateStudy, CandidateStudyError, StudyMechanism},
};
use constraint_solver_core::CpSolveBudget;
use thiserror::Error;

const USAGE: &str = "usage: candidate-search-study --model <replay.json> --capacity <K> [--mechanism NAME] [--budget unbounded|assignments:N|search-cycles:N|split-search-cycles:B:P] [--oracle-limit N] [--iterations N]\n\nMechanisms: baseline, mac, component-merge, scored-branch-and-bound, branching-canonical, branching-mrv, branching-effective-degree, branching-failure-weighted-degree. Branching arms require an unbounded capacity-one request.\n\nThe elapsed sample sums backend calls only. Each call consumes a fresh validated request. The final result is independently checked once. The optional exhaustive oracle is limited to 128 items and the requested raw assignment count.";

#[derive(Debug, Error)]
enum CliError {
    #[error("unknown study option {0:?}\n{USAGE}")]
    Option(OsString),
    #[error("study option {0} appears more than once")]
    Duplicate(&'static str),
    #[error("missing study argument {0}\n{USAGE}")]
    Missing(&'static str),
    #[error("invalid value for {flag}: {value:?}")]
    Argument { flag: &'static str, value: OsString },
    #[error("cannot read study replay {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot load study replay {path}: {source}")]
    Replay { path: PathBuf, source: ReplayError },
    #[error(transparent)]
    Study(#[from] CandidateStudyError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Output(#[from] io::Error),
}

#[expect(
    clippy::redundant_pub_crate,
    reason = "native entry is private to this binary"
)]
pub(super) fn main() -> ExitCode {
    match run(env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _written = writeln!(io::stderr().lock(), "error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: impl IntoIterator<Item = OsString>) -> Result<(), CliError> {
    let raw = args.into_iter().collect::<Vec<_>>();
    if matches!(raw.as_slice(), [help] if help == "--help" || help == "-h") {
        writeln!(io::stdout().lock(), "{USAGE}")?;
        return Ok(());
    }
    let study = parse(raw)?;
    let result = study.run()?;
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, &result)?;
    writeln!(stdout)?;
    Ok(())
}

fn parse(argv: impl IntoIterator<Item = OsString>) -> Result<CandidateStudy, CliError> {
    let mut arguments = argv.into_iter();
    let mut options = BTreeMap::new();
    while let Some(raw_flag) = arguments.next() {
        let flag = match raw_flag.to_str() {
            Some("--model") => "--model",
            Some("--capacity") => "--capacity",
            Some("--budget") => "--budget",
            Some("--mechanism") => "--mechanism",
            Some("--oracle-limit") => "--oracle-limit",
            Some("--iterations") => "--iterations",
            _ => return Err(CliError::Option(raw_flag)),
        };
        let value = arguments.next().ok_or(CliError::Missing(flag))?;
        if options.insert(flag, value).is_some() {
            return Err(CliError::Duplicate(flag));
        }
    }

    let path = PathBuf::from(
        options
            .remove("--model")
            .ok_or(CliError::Missing("--model"))?,
    );
    let capacity = parse_option(&options, "--capacity", |raw| raw.parse().ok())?
        .ok_or(CliError::Missing("--capacity"))?;
    let oracle_limit =
        parse_option::<NonZeroU64>(&options, "--oracle-limit", |raw| raw.parse().ok())?;
    let iterations = parse_option(&options, "--iterations", |raw| raw.parse().ok())?;
    let budget = parse_option(&options, "--budget", parse_budget)?;
    let mechanism = parse_option(&options, "--mechanism", |raw| match raw {
        "baseline" => Some(StudyMechanism::Baseline),
        "mac" => Some(StudyMechanism::Mac),
        "component-merge" => Some(StudyMechanism::ComponentMerge),
        "scored-branch-and-bound" => Some(StudyMechanism::ScoredBranchAndBound),
        "branching-canonical" => Some(StudyMechanism::BranchingCanonical),
        "branching-mrv" => Some(StudyMechanism::BranchingMrv),
        "branching-effective-degree" => Some(StudyMechanism::BranchingEffectiveDegree),
        "branching-failure-weighted-degree" => Some(StudyMechanism::BranchingFailureWeightedDegree),
        _ => None,
    })?;

    let bytes = fs::read(&path).map_err(|source| CliError::Read {
        path: path.clone(),
        source,
    })?;
    let model = CandidateSelectionReplay::from_json(&bytes)
        .map_err(|source| CliError::Replay { path, source })?;
    Ok(CandidateStudy::builder()
        .model(model)
        .capacity(capacity)
        .maybe_budget(budget)
        .maybe_mechanism(mechanism)
        .maybe_oracle_limit(oracle_limit)
        .maybe_iterations(iterations)
        .build()?)
}

fn parse_option<T>(
    options: &BTreeMap<&'static str, OsString>,
    flag: &'static str,
    parse_value: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>, CliError> {
    options
        .get(flag)
        .map(|value| {
            value
                .to_str()
                .and_then(parse_value)
                .ok_or_else(|| CliError::Argument {
                    flag,
                    value: value.clone(),
                })
        })
        .transpose()
}

fn parse_budget(raw: &str) -> Option<CpSolveBudget> {
    let parts = raw.split(':').collect::<Vec<_>>();
    match parts.as_slice() {
        ["unbounded"] => Some(CpSolveBudget::Unbounded),
        ["assignments", limit] => limit.parse().ok().map(CpSolveBudget::AssignmentLimit),
        ["search-cycles", limit] => limit.parse().ok().map(CpSolveBudget::search_cycle_limit),
        ["split-search-cycles", branching, propagation] => {
            Some(CpSolveBudget::split_search_cycle_limit(
                branching.parse().ok()?,
                propagation.parse().ok()?,
            ))
        }
        _ => None,
    }
}
