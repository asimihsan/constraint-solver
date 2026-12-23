// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Registered, deterministic workloads shared by CPU and allocation profilers.
//!
//! The descriptor is deliberately separate from capture tooling. It names the
//! problem, seed range, destroy size, and iteration budget; both an ordinary
//! final binary and the DHAT final binary execute the same descriptor. This is
//! what lets a result compare CPU and allocation captures without making a
//! profiler understand an LNS problem.

#![expect(
    clippy::map_err_ignore,
    clippy::shadow_reuse,
    clippy::shadow_same,
    reason = "the parser normalizes OS arguments at one typed boundary"
)]

use std::{
    fmt,
    num::{NonZeroU64, NonZeroUsize},
};

use serde::{Deserialize, Serialize};

use crate::candidate_profile::{CandidateProfileBackend, CandidateProfileCase};

mod execution;
mod result;
mod selector;

pub use execution::{PreparedRegisteredWorkload, prepare_registered_workload};
pub use result::{
    LnsCandidateValidationError, LnsProtocolRejection, LnsTerminalCause, LnsWorkloadTerminal,
    ScheduleShift, WorkloadQuality, WorkloadResult, WorkloadScore, WorkloadState, WorkloadTerminal,
};
pub use selector::{LnsSelector, LnsSelectorWorkspace};

/// The registered LNS problem families.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum LnsWorkload {
    /// Permutation-encoded 16-queens, exercising opaque selector composition.
    NQueensPermutation,
    /// Seeded sparse graph colouring, exercising the conflict-directed seam.
    GraphColouring,
    /// Mixed-arity declared employee scheduling, exercising static relatedness.
    EmployeeScheduling,
}

impl LnsWorkload {
    /// Stable command-line and manifest name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::NQueensPermutation => "nqueens-permutation",
            Self::GraphColouring => "graph-colouring",
            Self::EmployeeScheduling => "employee-scheduling",
        }
    }

    /// Parses a registered problem name.
    pub fn parse(value: &str) -> Result<Self, WorkloadError> {
        match value {
            "nqueens-permutation" => Ok(Self::NQueensPermutation),
            "graph-colouring" => Ok(Self::GraphColouring),
            "employee-scheduling" => Ok(Self::EmployeeScheduling),
            _ => Err(WorkloadError::UnknownWorkload(value.to_owned())),
        }
    }
}

/// One immutable descriptor accepted by both profiling final binaries.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LnsWorkloadDescriptor {
    /// Problem family.
    pub problem: LnsWorkload,
    /// First run seed.
    pub seed_start: u64,
    /// Number of consecutive seeds.
    pub seed_count: NonZeroU64,
    /// Variables freed by each LNS move.
    pub destroy: NonZeroUsize,
    /// Iteration budget for each seed.
    pub iterations: NonZeroU64,
    /// Optional conflict-bearing destroy policy. `None` is the historical
    /// `RandomK` policy and is omitted from serialized descriptors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<LnsSelector>,
}

/// A third registered catalog consumer that does not pretend that a
/// candidate solve has an LNS terminal report.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CandidateWorkloadDescriptor {
    /// Candidate fixture.
    pub case: CandidateProfileCase,
    /// Candidate backend.
    pub backend: CandidateProfileBackend,
    /// Repeated solves in the measured boundary.
    pub repetitions: NonZeroU64,
}

/// One of the workloads available to `profile:mem`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum RegisteredWorkload {
    /// LNS workload descriptor.
    Lns(LnsWorkloadDescriptor),
    /// Existing candidate-selection catalog descriptor.
    Candidate(CandidateWorkloadDescriptor),
}

impl RegisteredWorkload {
    /// Stable human-readable name for logs and artifact paths.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Lns(descriptor) => descriptor.problem.name(),
            Self::Candidate(_) => "candidate-selection",
        }
    }

    /// Complete command-line arguments accepted by both final binaries.
    #[must_use]
    pub fn arguments(&self) -> Vec<String> {
        match self {
            Self::Lns(descriptor) => {
                let mut arguments = vec![
                    descriptor.problem.name().to_owned(),
                    "--seed-start".to_owned(),
                    descriptor.seed_start.to_string(),
                    "--seed-count".to_owned(),
                    descriptor.seed_count.to_string(),
                    "--destroy".to_owned(),
                    descriptor.destroy.to_string(),
                    "--iterations".to_owned(),
                    descriptor.iterations.to_string(),
                ];
                if let Some(selector) = descriptor.selector {
                    arguments.extend(["--selector".to_owned(), selector.name().to_owned()]);
                }
                arguments
            }
            Self::Candidate(descriptor) => vec![
                "candidate-selection".to_owned(),
                "--case".to_owned(),
                descriptor.case.name().to_owned(),
                "--backend".to_owned(),
                descriptor.backend.name().to_owned(),
                "--repetitions".to_owned(),
                descriptor.repetitions.to_string(),
            ],
        }
    }
}

/// Errors at the typed workload boundary.
#[derive(Debug)]
pub enum WorkloadError {
    /// A workload name was not registered.
    UnknownWorkload(String),
    /// A required argument was absent.
    MissingArgument(&'static str),
    /// An argument was not a positive integer.
    InvalidArgument {
        /// Argument name.
        name: &'static str,
        /// Supplied value.
        value: String,
    },
    /// A policy was supplied for a problem family that cannot use it.
    SelectorNotSupported {
        /// Problem family receiving the unsupported policy.
        problem: LnsWorkload,
        /// Supplied policy.
        selector: LnsSelector,
    },
    /// Candidate catalog parsing or execution failed.
    Candidate(String),
}

impl fmt::Display for WorkloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownWorkload(value) => {
                write!(f, "unknown registered workload: {value}")
            }
            Self::MissingArgument(name) => write!(f, "missing argument: {name}"),
            Self::InvalidArgument { name, value } => write!(f, "invalid {name}: {value}"),
            Self::SelectorNotSupported { problem, selector } => write!(
                f,
                "selector {} is not supported for {}",
                selector.name(),
                problem.name()
            ),
            Self::Candidate(error) => write!(f, "candidate workload failed: {error}"),
        }
    }
}

impl std::error::Error for WorkloadError {}

/// Parses `profile-workload <workload> --seed-start N --seed-count N
/// --destroy N --iterations N [--selector POLICY]`, or the existing candidate
/// options after `candidate-selection`.
pub fn parse_args<I>(arguments: I) -> Result<RegisteredWorkload, WorkloadError>
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let mut arguments = arguments.into_iter();
    let workload = arguments
        .next()
        .ok_or(WorkloadError::MissingArgument("workload"))?
        .into_string()
        .map_err(|_| WorkloadError::InvalidArgument {
            name: "workload",
            value: "non-UTF8".to_owned(),
        })?;
    if workload == "candidate-selection" {
        return parse_candidate(arguments);
    }
    let problem = LnsWorkload::parse(&workload)?;
    let mut seed_start = None;
    let mut seed_count = None;
    let mut destroy = None;
    let mut iterations = None;
    let mut selector = None;
    let mut arguments = arguments;
    while let Some(option) = arguments.next() {
        let option = option
            .into_string()
            .map_err(|_| WorkloadError::InvalidArgument {
                name: "option",
                value: "non-UTF8".to_owned(),
            })?;
        let name = match option.as_str() {
            "--seed-start" => "seed-start",
            "--seed-count" => "seed-count",
            "--destroy" => "destroy",
            "--iterations" => "iterations",
            "--selector" => "selector",
            _ => {
                return Err(WorkloadError::InvalidArgument {
                    name: "option",
                    value: option,
                });
            }
        };
        let value = arguments
            .next()
            .ok_or(WorkloadError::MissingArgument(name))?
            .into_string()
            .map_err(|_| WorkloadError::InvalidArgument {
                name,
                value: "non-UTF8".to_owned(),
            })?;
        match name {
            "seed-start" => seed_start = Some(parse_u64(name, &value)?),
            "seed-count" => seed_count = Some(parse_nonzero_u64(name, &value)?),
            "destroy" => destroy = Some(parse_nonzero_usize(name, &value)?),
            "iterations" => iterations = Some(parse_nonzero_u64(name, &value)?),
            "selector" => selector = Some(LnsSelector::parse(&value)?),
            _ => {
                return Err(WorkloadError::InvalidArgument {
                    name: "option",
                    value: option,
                });
            }
        }
    }
    if problem == LnsWorkload::NQueensPermutation
        && let Some(selector) = selector
    {
        return Err(WorkloadError::SelectorNotSupported { problem, selector });
    }
    Ok(RegisteredWorkload::Lns(LnsWorkloadDescriptor {
        problem,
        seed_start: seed_start.ok_or(WorkloadError::MissingArgument("--seed-start"))?,
        seed_count: seed_count.ok_or(WorkloadError::MissingArgument("--seed-count"))?,
        destroy: destroy.ok_or(WorkloadError::MissingArgument("--destroy"))?,
        iterations: iterations.ok_or(WorkloadError::MissingArgument("--iterations"))?,
        selector,
    }))
}

fn parse_candidate<I>(arguments: I) -> Result<RegisteredWorkload, WorkloadError>
where
    I: IntoIterator<Item = std::ffi::OsString>,
{
    let mut case = None;
    let mut backend = None;
    let mut repetitions = None;
    let mut args = arguments.into_iter();
    while let Some(option) = args.next() {
        let option = option
            .into_string()
            .map_err(|_| WorkloadError::InvalidArgument {
                name: "option",
                value: "non-UTF8".to_owned(),
            })?;
        let name = match option.as_str() {
            "--case" => "case",
            "--backend" => "backend",
            "--repetitions" => "repetitions",
            _ => {
                return Err(WorkloadError::InvalidArgument {
                    name: "option",
                    value: option,
                });
            }
        };
        let value = args
            .next()
            .ok_or(WorkloadError::MissingArgument(name))?
            .into_string()
            .map_err(|_| WorkloadError::InvalidArgument {
                name,
                value: "non-UTF8".to_owned(),
            })?;
        match name {
            "case" => {
                case = Some(
                    CandidateProfileCase::parse(&value)
                        .map_err(|error| WorkloadError::Candidate(error.to_string()))?,
                );
            }
            "backend" => {
                backend = Some(
                    CandidateProfileBackend::parse(&value)
                        .map_err(|error| WorkloadError::Candidate(error.to_string()))?,
                );
            }
            "repetitions" => repetitions = Some(parse_nonzero_u64(name, &value)?),
            _ => {}
        }
    }
    let case = case.ok_or(WorkloadError::MissingArgument("--case"))?;
    let backend = backend.ok_or(WorkloadError::MissingArgument("--backend"))?;
    let repetitions = repetitions.ok_or(WorkloadError::MissingArgument("--repetitions"))?;
    Ok(RegisteredWorkload::Candidate(CandidateWorkloadDescriptor {
        case,
        backend,
        repetitions,
    }))
}

fn parse_u64(name: &'static str, value: &str) -> Result<u64, WorkloadError> {
    value.parse().map_err(|_| WorkloadError::InvalidArgument {
        name,
        value: value.to_owned(),
    })
}

fn parse_nonzero_u64(name: &'static str, value: &str) -> Result<NonZeroU64, WorkloadError> {
    NonZeroU64::new(parse_u64(name, value)?).ok_or_else(|| WorkloadError::InvalidArgument {
        name,
        value: value.to_owned(),
    })
}

fn parse_nonzero_usize(name: &'static str, value: &str) -> Result<NonZeroUsize, WorkloadError> {
    NonZeroUsize::new(value.parse().map_err(|_| WorkloadError::InvalidArgument {
        name,
        value: value.to_owned(),
    })?)
    .ok_or_else(|| WorkloadError::InvalidArgument {
        name,
        value: value.to_owned(),
    })
}

/// Executes one descriptor, with fixture construction outside the measured
/// repeated solve loop.
pub fn run_registered_workload(
    workload: RegisteredWorkload,
) -> Result<WorkloadResult, WorkloadError> {
    prepare_registered_workload(workload)?.run()
}
