// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Deterministic scheduling headroom study.

use std::fs;
use std::path::Path;

use crate::publication::StagedDirectory;

mod analysis;
mod menu;
mod protocol;
mod render;
mod runner;
mod scorer;

pub use analysis::{analyze, row_key, validate_rows};
pub use protocol::{GroupSpec, HeadroomProtocol, LineageSpec, ProtocolError, checked_in_protocol};
pub use render::render_markdown;
pub use runner::{HeadroomStudyReport, RunnerError, run_headroom_probe};
pub use scorer::{FixedSetProjectionWork, FixedSetScorer, FixedSetScorerWork};
pub use types::{
    AnalysisReport, CheckerEvidence, Classification, EngineOutcome, GroupId, GroupKey, GroupResult,
    InstanceId, LineageId, RootId, SetId, SetRole, Split, StreamLabel, StreamRole, StreamSpec,
    TerminalKind, TrialKey, TrialRow, TrialSplit, ValidationDiagnostic, WorkEvidence,
};

/// Atomically publishes one complete JSON and Markdown study bundle.
pub fn publish_headroom_probe(
    output: &Path,
    report: &HeadroomStudyReport,
) -> Result<(), Box<dyn std::error::Error>> {
    let staging = StagedDirectory::create(output)?;
    fs::write(
        staging.path().join("scheduling-headroom.json"),
        terminal_newline(serde_json::to_string_pretty(report)?),
    )?;
    fs::write(
        staging.path().join("scheduling-headroom.md"),
        terminal_newline(render_markdown(&report.analysis)),
    )?;
    staging.publish(output)?;
    Ok(())
}

fn terminal_newline(mut contents: String) -> String {
    if !contents.ends_with('\n') {
        contents.push('\n');
    }
    contents
}

mod types;
