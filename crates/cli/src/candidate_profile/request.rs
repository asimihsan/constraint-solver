// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use std::{ffi::OsString, num::NonZeroU64};

use super::{
    CandidateProfileBackend, CandidateProfileCase, CandidateProfileSummary,
    CandidateProfileWorkload, ProfileError,
};

/// Parsed candidate profile request before fixture and backend preparation.
pub struct CandidateProfileRequest {
    case: CandidateProfileCase,
    backend: CandidateProfileBackend,
    repetitions: NonZeroU64,
}

impl CandidateProfileRequest {
    /// Prepares the fixture/backend once and retains the requested solve count.
    pub fn prepare(self) -> Result<PreparedCandidateProfileRun, ProfileError> {
        Ok(PreparedCandidateProfileRun {
            workload: CandidateProfileWorkload::prepare(self.case, self.backend)?,
            repetitions: self.repetitions,
        })
    }
}

/// A prepared profile invocation whose `run` method is the measured boundary.
pub struct PreparedCandidateProfileRun {
    workload: CandidateProfileWorkload,
    repetitions: NonZeroU64,
}

impl PreparedCandidateProfileRun {
    /// Repeats only the public solver workflow over the already prepared fixture.
    pub fn run(&self) -> Result<CandidateProfileSummary, ProfileError> {
        self.workload.run(self.repetitions)
    }
}

/// Parses and runs `--case`, `--backend`, and `--repetitions` arguments.
pub fn run_args<I>(arguments: I) -> Result<CandidateProfileSummary, ProfileError>
where
    I: IntoIterator<Item = OsString>,
{
    parse_args(arguments)?.prepare()?.run()
}

/// Parses a candidate profiling request without constructing its fixture.
pub fn parse_args<I>(arguments: I) -> Result<CandidateProfileRequest, ProfileError>
where
    I: IntoIterator<Item = OsString>,
{
    let mut case = None;
    let mut backend = None;
    let mut repetitions = None;
    let mut args = arguments.into_iter();
    while let Some(raw_argument) = args.next() {
        let argument =
            raw_argument
                .into_string()
                .map_err(|_utf8_error| ProfileError::InvalidArgument {
                    name: "option",
                    value: "non-UTF8".to_owned(),
                })?;
        let option = match argument.as_str() {
            "--case" => ProfileOption::Case,
            "--backend" => ProfileOption::Backend,
            "--repetitions" => ProfileOption::Repetitions,
            other => {
                return Err(ProfileError::InvalidArgument {
                    name: "option",
                    value: other.to_owned(),
                });
            }
        };
        let value = args
            .next()
            .ok_or_else(|| ProfileError::MissingArgument(option.flag()))?
            .into_string()
            .map_err(|_utf8_error| ProfileError::InvalidArgument {
                name: option.name(),
                value: "non-UTF8".to_owned(),
            })?;
        match option {
            ProfileOption::Case => case = Some(CandidateProfileCase::parse(&value)?),
            ProfileOption::Backend => backend = Some(CandidateProfileBackend::parse(&value)?),
            ProfileOption::Repetitions => {
                let parsed = value
                    .parse()
                    .map_err(|_error| ProfileError::InvalidArgument {
                        name: option.name(),
                        value: value.clone(),
                    })?;
                repetitions =
                    Some(
                        NonZeroU64::new(parsed).ok_or_else(|| ProfileError::InvalidArgument {
                            name: option.name(),
                            value,
                        })?,
                    );
            }
        }
    }
    Ok(CandidateProfileRequest {
        case: case.ok_or(ProfileError::MissingArgument("--case"))?,
        backend: backend.ok_or(ProfileError::MissingArgument("--backend"))?,
        repetitions: repetitions.ok_or(ProfileError::MissingArgument("--repetitions"))?,
    })
}

#[derive(Clone, Copy)]
enum ProfileOption {
    Case,
    Backend,
    Repetitions,
}

impl ProfileOption {
    const fn name(self) -> &'static str {
        match self {
            Self::Case => "case",
            Self::Backend => "backend",
            Self::Repetitions => "repetitions",
        }
    }

    const fn flag(self) -> &'static str {
        match self {
            Self::Case => "--case",
            Self::Backend => "--backend",
            Self::Repetitions => "--repetitions",
        }
    }
}
