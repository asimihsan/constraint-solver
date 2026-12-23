// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Benchmark profile metadata writer.

use std::{
    ffi::OsString,
    fs::File,
    io::{BufRead as _, BufReader, Write as _},
    path::PathBuf,
    process::Command,
};

use serde::{Deserialize, Serialize};

use constraint_solver_core::{
    CheckerStatus, ProfileArtifactKind, ProfileArtifactMetadata, ProfileToolSummaryField,
    RunMetadata,
};

use super::{
    BenchmarkError, manifest::BenchTier, next_value, observability::create_output_writer,
    parse_tier,
};

const PROFILE_SCHEMA: &str = "constraint-solver-benchmark-profile/v1";

pub(super) fn write_metadata(
    raw_args: impl IntoIterator<Item = OsString>,
) -> Result<(), BenchmarkError> {
    let command = ProfileMetadataCommand::parse(raw_args)?;
    let rustc = rustc_verbose()?;
    let target = rustc_host(&rustc).unwrap_or("unknown").to_owned();
    let profiles = profile_artifacts(&command, &rustc, &target)?;
    let metadata = BenchmarkProfileMetadata {
        schema: PROFILE_SCHEMA,
        allocator: command.allocator,
        tier: command.tier,
        manifest: command.manifest_path.display().to_string(),
        target,
        rustc,
        binary_size_bytes: command.binary_size_bytes,
        peak_rss_bytes: command.peak_rss_bytes,
        terminal_jsonl: command.terminal_jsonl.display().to_string(),
        events_jsonl: command.events_jsonl.display().to_string(),
        compact_log: command.compact_log.display().to_string(),
        time_stderr: command.time_stderr.display().to_string(),
        summary_stdout: command.summary_stdout.display().to_string(),
        profiles,
    };

    let mut writer = create_output_writer(&command.metadata_json)?;
    serde_json::to_writer_pretty(&mut writer, &metadata)?;
    writeln!(writer)?;
    writer.flush()?;
    Ok(())
}

#[derive(Debug)]
struct ProfileMetadataCommand {
    manifest_path: PathBuf,
    tier: BenchTier,
    terminal_jsonl: PathBuf,
    events_jsonl: PathBuf,
    compact_log: PathBuf,
    time_stderr: PathBuf,
    summary_stdout: PathBuf,
    metadata_json: PathBuf,
    allocator: String,
    binary_size_bytes: u64,
    peak_rss_bytes: Option<u64>,
}

impl ProfileMetadataCommand {
    fn parse(raw_args: impl IntoIterator<Item = OsString>) -> Result<Self, BenchmarkError> {
        let mut args = raw_args.into_iter();
        let Some(manifest_path) = args.next() else {
            return Err(BenchmarkError::ProfileUsage);
        };

        let mut tier = None;
        let mut terminal_jsonl = None;
        let mut events_jsonl = None;
        let mut compact_log = None;
        let mut time_stderr = None;
        let mut summary_stdout = None;
        let mut metadata_json = None;
        let mut allocator = None;
        let mut binary_size_bytes = None;
        let mut peak_rss_bytes = None;

        while let Some(raw_option) = args.next() {
            let option = raw_option
                .into_string()
                .map_err(|_invalid| BenchmarkError::InvalidUtf8)?;
            match option.as_str() {
                "--tier" => tier = Some(parse_tier(next_value(&mut args, "--tier")?)?),
                "--terminal-jsonl" => {
                    terminal_jsonl =
                        Some(PathBuf::from(next_value(&mut args, "--terminal-jsonl")?));
                }
                "--events-jsonl" => {
                    events_jsonl = Some(PathBuf::from(next_value(&mut args, "--events-jsonl")?));
                }
                "--log" => compact_log = Some(PathBuf::from(next_value(&mut args, "--log")?)),
                "--time-stderr" => {
                    time_stderr = Some(PathBuf::from(next_value(&mut args, "--time-stderr")?));
                }
                "--summary-stdout" => {
                    summary_stdout =
                        Some(PathBuf::from(next_value(&mut args, "--summary-stdout")?));
                }
                "--metadata-json" => {
                    metadata_json = Some(PathBuf::from(next_value(&mut args, "--metadata-json")?));
                }
                "--allocator" => allocator = Some(next_value(&mut args, "--allocator")?),
                "--binary-size-bytes" => {
                    binary_size_bytes = Some(parse_u64(
                        "--binary-size-bytes",
                        next_value(&mut args, "--binary-size-bytes")?,
                    )?);
                }
                "--peak-rss-bytes" => {
                    peak_rss_bytes = Some(parse_optional_u64(
                        "--peak-rss-bytes",
                        next_value(&mut args, "--peak-rss-bytes")?,
                    )?);
                }
                other => return Err(BenchmarkError::UnknownOption(other.to_owned())),
            }
        }

        Ok(Self {
            manifest_path: PathBuf::from(manifest_path),
            tier: tier.ok_or(BenchmarkError::ProfileUsage)?,
            terminal_jsonl: terminal_jsonl.ok_or(BenchmarkError::ProfileUsage)?,
            events_jsonl: events_jsonl.ok_or(BenchmarkError::ProfileUsage)?,
            compact_log: compact_log.ok_or(BenchmarkError::ProfileUsage)?,
            time_stderr: time_stderr.ok_or(BenchmarkError::ProfileUsage)?,
            summary_stdout: summary_stdout.ok_or(BenchmarkError::ProfileUsage)?,
            metadata_json: metadata_json.ok_or(BenchmarkError::ProfileUsage)?,
            allocator: allocator.ok_or(BenchmarkError::ProfileUsage)?,
            binary_size_bytes: binary_size_bytes.ok_or(BenchmarkError::ProfileUsage)?,
            peak_rss_bytes: peak_rss_bytes.ok_or(BenchmarkError::ProfileUsage)?,
        })
    }
}

fn parse_u64(field: &str, value: String) -> Result<u64, BenchmarkError> {
    value
        .parse()
        .map_err(|_error| BenchmarkError::InvalidUnsigned {
            field: field.to_owned(),
            value,
        })
}

fn parse_optional_u64(field: &str, value: String) -> Result<Option<u64>, BenchmarkError> {
    if value == "null" {
        return Ok(None);
    }
    parse_u64(field, value).map(Some)
}

#[derive(Clone, Debug, Serialize)]
struct BenchmarkProfileMetadata {
    schema: &'static str,
    allocator: String,
    tier: BenchTier,
    manifest: String,
    target: String,
    rustc: String,
    binary_size_bytes: u64,
    peak_rss_bytes: Option<u64>,
    terminal_jsonl: String,
    events_jsonl: String,
    compact_log: String,
    time_stderr: String,
    summary_stdout: String,
    profiles: Vec<ProfileArtifactMetadata>,
}

#[derive(Deserialize)]
struct TerminalProfileRow {
    run: RunMetadata,
    backend: String,
    checker_status: CheckerStatus,
}

fn profile_artifacts(
    command: &ProfileMetadataCommand,
    rustc: &str,
    target: &str,
) -> Result<Vec<ProfileArtifactMetadata>, BenchmarkError> {
    let reader = BufReader::new(File::open(&command.terminal_jsonl)?);
    let mut profiles = Vec::new();
    for row_result in reader.lines() {
        let line = row_result?;
        if line.trim().is_empty() {
            continue;
        }
        let row: TerminalProfileRow = serde_json::from_str(&line)?;
        profiles.push(profile_for_row(command, rustc, target, &row));
    }
    Ok(profiles)
}

fn profile_for_row(
    command: &ProfileMetadataCommand,
    rustc: &str,
    target: &str,
    row: &TerminalProfileRow,
) -> ProfileArtifactMetadata {
    let command_label = row
        .run
        .command
        .clone()
        .unwrap_or_else(|| "constraint-solver-cli bench".to_owned());
    let mut profile = ProfileArtifactMetadata::new(
        ProfileArtifactKind::Memory,
        command_label,
        row.backend.clone(),
        &row.run,
        row.checker_status,
        command.time_stderr.display().to_string(),
    )
    .with_summary_field(ProfileToolSummaryField::new(
        "allocator",
        &command.allocator,
    ))
    .with_summary_field(ProfileToolSummaryField::new(
        "binary-size-bytes",
        command.binary_size_bytes.to_string(),
    ))
    .with_summary_field(ProfileToolSummaryField::new(
        "terminal-jsonl",
        command.terminal_jsonl.display().to_string(),
    ))
    .with_summary_field(ProfileToolSummaryField::new(
        "events-jsonl",
        command.events_jsonl.display().to_string(),
    ))
    .with_summary_field(ProfileToolSummaryField::new(
        "compact-log",
        command.compact_log.display().to_string(),
    ))
    .with_summary_field(ProfileToolSummaryField::new(
        "summary-stdout",
        command.summary_stdout.display().to_string(),
    ))
    .with_summary_field(ProfileToolSummaryField::new("target", target))
    .with_summary_field(ProfileToolSummaryField::new("rustc", rustc));

    if let Some(peak_rss_bytes) = command.peak_rss_bytes {
        profile = profile.with_summary_field(ProfileToolSummaryField::new(
            "peak-rss-bytes",
            peak_rss_bytes.to_string(),
        ));
    }
    profile
}

fn rustc_verbose() -> Result<String, BenchmarkError> {
    let output = Command::new("rustc")
        .arg("--version")
        .arg("--verbose")
        .output()?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned())
}

fn rustc_host(rustc_verbose: &str) -> Option<&str> {
    rustc_verbose
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
}
