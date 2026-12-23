// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark command plumbing.

#![allow(
    clippy::pub_with_shorthand,
    clippy::redundant_pub_crate,
    reason = "The private CLI benchmark module shares typed command errors with main.rs."
)]

mod families;
mod manifest;
mod observability;
mod profile;
mod record;
mod replay;
mod runner;

use std::{
    ffi::OsString,
    io,
    path::{Component, Path, PathBuf},
};

use thiserror::Error;

use manifest::BenchTier;
pub(crate) use manifest::BenchmarkManifest;
use observability::BenchmarkObservabilityPaths;
use runner::{BenchmarkRunRequest, run_manifest};

#[derive(Debug, Error)]
pub(crate) enum BenchmarkError {
    #[error(
        "usage: constraint-solver-cli bench <manifest> --tier <quick|large> --jsonl <path> [--events-jsonl <path>] [--log <path>]"
    )]
    Usage,
    #[error(
        "usage: constraint-solver-cli bench-profile-metadata <manifest> --tier <quick|large> --terminal-jsonl <path> --events-jsonl <path> --log <path> --time-stderr <path> --summary-stdout <path> --metadata-json <path> --allocator <name> --binary-size-bytes <bytes> --peak-rss-bytes <bytes|null>"
    )]
    ProfileUsage,
    #[error("benchmark argument must be valid UTF-8")]
    InvalidUtf8,
    #[error("unknown benchmark option: {0}")]
    UnknownOption(String),
    #[error("missing value for benchmark option: {0}")]
    MissingOptionValue(String),
    #[error("benchmark output paths must be distinct: {0}")]
    DuplicateOutputPath(String),
    #[error("invalid benchmark tier: {0}")]
    InvalidTier(String),
    #[error("invalid unsigned integer for {field}: {value}")]
    InvalidUnsigned { field: String, value: String },
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Observability(#[from] constraint_solver_core::ObservabilitySinkError),
    #[error("benchmark manifest validation failed: {0}")]
    Validation(String),
    #[error("benchmark run failed policy checks: {0}")]
    Policy(String),
    #[error(transparent)]
    CandidateReplay(#[from] replay::ReplayCaseError),
    #[error("benchmark family execution failed: {0}")]
    Execution(String),
}

pub(crate) fn run(raw_args: impl IntoIterator<Item = OsString>) -> Result<(), BenchmarkError> {
    let command = BenchCommand::parse(raw_args)?;
    run_manifest(BenchmarkRunRequest {
        manifest_path: command.manifest_path,
        tier: command.tier,
        jsonl_path: command.jsonl_path,
        observability_paths: command.observability_paths,
    })
}

pub(crate) fn write_profile_metadata(
    raw_args: impl IntoIterator<Item = OsString>,
) -> Result<(), BenchmarkError> {
    profile::write_metadata(raw_args)
}

struct BenchCommand {
    manifest_path: PathBuf,
    tier: BenchTier,
    jsonl_path: PathBuf,
    observability_paths: BenchmarkObservabilityPaths,
}

impl BenchCommand {
    fn parse(raw_args: impl IntoIterator<Item = OsString>) -> Result<Self, BenchmarkError> {
        let mut args = raw_args.into_iter();
        let Some(manifest_path) = args.next() else {
            return Err(BenchmarkError::Usage);
        };
        let mut tier = None;
        let mut terminal_jsonl_path = None;
        let mut events_jsonl_path = None;
        let mut log_path = None;
        while let Some(raw_option) = args.next() {
            let option = raw_option
                .into_string()
                .map_err(|_invalid| BenchmarkError::InvalidUtf8)?;
            match option.as_str() {
                "--tier" => tier = Some(parse_tier(next_value(&mut args, "--tier")?)?),
                "--jsonl" => {
                    terminal_jsonl_path = Some(PathBuf::from(next_value(&mut args, "--jsonl")?));
                }
                "--events-jsonl" => {
                    events_jsonl_path =
                        Some(PathBuf::from(next_value(&mut args, "--events-jsonl")?));
                }
                "--log" => log_path = Some(PathBuf::from(next_value(&mut args, "--log")?)),
                other => return Err(BenchmarkError::UnknownOption(other.to_owned())),
            }
        }
        let jsonl_path = terminal_jsonl_path.ok_or(BenchmarkError::Usage)?;
        validate_distinct_output_paths(
            &jsonl_path,
            events_jsonl_path.as_deref(),
            log_path.as_deref(),
        )?;
        Ok(Self {
            manifest_path: PathBuf::from(manifest_path),
            tier: tier.ok_or(BenchmarkError::Usage)?,
            jsonl_path,
            observability_paths: BenchmarkObservabilityPaths::new(events_jsonl_path, log_path),
        })
    }
}

fn validate_distinct_output_paths(
    jsonl_path: &Path,
    events_jsonl_path: Option<&Path>,
    log_path: Option<&Path>,
) -> Result<(), BenchmarkError> {
    let jsonl = normalized_output_path(jsonl_path)?;
    for (label, optional_path) in [("events-jsonl", events_jsonl_path), ("log", log_path)] {
        let Some(candidate_path) = optional_path else {
            continue;
        };
        if normalized_output_path(candidate_path)? == jsonl {
            return Err(BenchmarkError::DuplicateOutputPath(format!(
                "--jsonl and --{label}"
            )));
        }
    }
    if let (Some(events), Some(log)) = (events_jsonl_path, log_path)
        && normalized_output_path(events)? == normalized_output_path(log)?
    {
        return Err(BenchmarkError::DuplicateOutputPath(
            "--events-jsonl and --log".to_owned(),
        ));
    }
    Ok(())
}

fn normalized_output_path(path: &Path) -> Result<PathBuf, BenchmarkError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    Ok(normalize_components(&absolute))
}

fn normalize_components(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                normalized.push(other.as_os_str());
            }
        }
    }
    normalized
}

pub(super) fn next_value(
    args: &mut impl Iterator<Item = OsString>,
    option: &str,
) -> Result<String, BenchmarkError> {
    args.next()
        .ok_or_else(|| BenchmarkError::MissingOptionValue(option.to_owned()))?
        .into_string()
        .map_err(|_invalid| BenchmarkError::InvalidUtf8)
}

pub(super) fn parse_tier(value: String) -> Result<BenchTier, BenchmarkError> {
    value
        .parse()
        .map_err(|()| BenchmarkError::InvalidTier(value))
}
