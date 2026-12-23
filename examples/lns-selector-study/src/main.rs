// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Atomic artifact writer for the matched destroy-set selector study.

use std::error::Error;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use constraint_solver_example_lns_selector_study::aggregate::{PairwiseAggregate, derive_pairwise};
use constraint_solver_example_lns_selector_study::manifest::FixtureManifest;
use constraint_solver_example_lns_selector_study::protocol::{
    FIXTURE_MANIFEST_DOCUMENT, PROTOCOL_DOCUMENT, StudyProtocol,
};
use constraint_solver_example_lns_selector_study::publication::{
    StagedDirectory, write_file_atomically,
};
use constraint_solver_example_lns_selector_study::report::{RunRow, render_report, validate_rows};
use constraint_solver_example_lns_selector_study::runner::{run_full, run_replay_slice};
use constraint_solver_example_lns_selector_study::verification::{
    verify_production_rows, verify_study_rows,
};
use serde::{Deserialize, Serialize};

const BUILD_PROFILE: &str = env!("SELECTOR_STUDY_BUILD_PROFILE");
const ARTIFACT_SCHEMA_VERSION: u16 = 1;
const ARTIFACT_FILENAMES: [&str; 7] = [
    "aggregates.json",
    "artifact-manifest.json",
    "fixture-manifest.json",
    "protocol.toml",
    "raw-results.jsonl",
    "replay-slice.jsonl",
    "report.md",
];

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct ArtifactManifest {
    schema_version: u16,
    files: Vec<String>,
    serialized_single_process: bool,
    study_rows: usize,
    replay_rows: usize,
}

fn main() -> Result<(), Box<dyn Error>> {
    require_test_release(BUILD_PROFILE)?;
    let mut arguments = std::env::args().skip(1);
    let output = arguments
        .next()
        .ok_or("usage: lns-selector-study <output-directory>")?;
    if output == "manifest" {
        let manifest = serde_json::to_string_pretty(&FixtureManifest::realize())?;
        if let Some(path) = arguments.next() {
            if arguments.next().is_some() {
                return Err("manifest accepts at most one output path".into());
            }
            let manifest_path = PathBuf::from(path);
            write_file_atomically(&manifest_path, format!("{manifest}\n").as_bytes())?;
        } else {
            std::io::stdout().lock().write_all(manifest.as_bytes())?;
        }
        return Ok(());
    }
    if output == "render-report" {
        let evidence = arguments
            .next()
            .ok_or("render-report requires an evidence directory")?;
        let destination = arguments
            .next()
            .ok_or("render-report requires an output path")?;
        if arguments.next().is_some() {
            return Err("render-report accepts exactly two paths".into());
        }
        render_retained_report(Path::new(&evidence), Path::new(&destination))?;
        return Ok(());
    }
    if arguments.next().is_some() {
        return Err("unexpected extra argument".into());
    }
    let output_path = PathBuf::from(output);
    if output_path.exists() {
        return Err("output directory already exists; refusing overwrite".into());
    }
    let staging = StagedDirectory::create(&output_path)?;
    let temporary = staging.path();

    let protocol = StudyProtocol::load()?;
    let frozen_manifest: FixtureManifest = serde_json::from_str(FIXTURE_MANIFEST_DOCUMENT)?;
    if frozen_manifest != FixtureManifest::realize() {
        return Err("readable fixture manifest differs from realized fixtures".into());
    }
    let rows = run_full(&protocol);
    verify_study_rows(&rows, &protocol, &frozen_manifest)?;
    let aggregates = derive_pairwise(&rows)?;
    let replay = run_replay_slice(&protocol);
    validate_rows(&replay)?;
    if replay.len() != usize::try_from(protocol.deterministic_slice.expected_rows)? {
        return Err("replay-slice row count differs from frozen protocol".into());
    }
    assert_replay(&rows, &replay)?;
    write_jsonl(&temporary.join("raw-results.jsonl"), &rows)?;
    write_jsonl(&temporary.join("replay-slice.jsonl"), &replay)?;
    write_json(&temporary.join("aggregates.json"), &aggregates)?;
    fs::write(temporary.join("protocol.toml"), PROTOCOL_DOCUMENT)?;
    write_json(&temporary.join("fixture-manifest.json"), &frozen_manifest)?;
    fs::write(
        temporary.join("report.md"),
        render_report(&rows, &aggregates),
    )?;
    let artifact_manifest = ArtifactManifest {
        schema_version: ARTIFACT_SCHEMA_VERSION,
        files: ARTIFACT_FILENAMES.map(str::to_owned).to_vec(),
        serialized_single_process: true,
        study_rows: rows.len(),
        replay_rows: replay.len(),
    };
    write_json(
        &temporary.join("artifact-manifest.json"),
        &artifact_manifest,
    )?;
    verify_production_artifact_bundle(temporary)?;
    staging.publish(&output_path)?;
    Ok(())
}

fn render_retained_report(evidence: &Path, destination: &Path) -> Result<(), Box<dyn Error>> {
    verify_production_artifact_bundle(evidence)?;
    let raw = fs::read_to_string(evidence.join("raw-results.jsonl"))?;
    let rows: Vec<RunRow> = raw
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let aggregates: Vec<PairwiseAggregate> =
        serde_json::from_slice(&fs::read(evidence.join("aggregates.json"))?)?;
    write_file_atomically(destination, render_report(&rows, &aggregates).as_bytes())?;
    Ok(())
}

fn require_test_release(profile: &str) -> Result<(), Box<dyn Error>> {
    if profile == "test-release" {
        Ok(())
    } else {
        Err(format!(
            "selector study requires compile-time Cargo profile test-release; binary was built with {profile}"
        )
        .into())
    }
}

fn write_jsonl(path: &Path, rows: &[RunRow]) -> Result<(), Box<dyn Error>> {
    let mut encoded = String::new();
    for row in rows {
        encoded.push_str(&serde_json::to_string(row)?);
        encoded.push('\n');
    }
    fs::write(path, encoded)?;
    Ok(())
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), Box<dyn Error>> {
    let mut encoded = serde_json::to_string_pretty(value)?;
    encoded.push('\n');
    fs::write(path, encoded)?;
    Ok(())
}

fn assert_replay(canonical: &[RunRow], replay: &[RunRow]) -> Result<(), Box<dyn Error>> {
    let expected: Vec<&RunRow> = canonical
        .iter()
        .filter(|row| row.search_seed == 11)
        .collect();
    if expected.len() != replay.len() {
        return Err("canonical seed-11 slice has the wrong row count".into());
    }
    for (original, repeated) in expected.into_iter().zip(replay) {
        let mut left = original.clone();
        let mut right = repeated.clone();
        left.wall_time_ns = 0;
        right.wall_time_ns = 0;
        if left != right {
            return Err(format!(
                "deterministic replay diverged for {} seed {} arm {}",
                original.fixture_id, original.search_seed, original.arm_id
            )
            .into());
        }
    }
    Ok(())
}

/// Validates only artifact shape, serialization, structural rows, and report
/// derivation. This path never executes the 1,300-cell study.
fn validate_artifact_bundle(directory: &Path) -> Result<(), Box<dyn Error>> {
    let mut actual = fs::read_dir(directory)?
        .map(|entry| {
            entry?
                .file_name()
                .into_string()
                .map_err(|_filename| std::io::Error::other("artifact filename is not UTF-8"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    actual.sort_unstable();
    let expected = ARTIFACT_FILENAMES.map(str::to_owned).to_vec();
    if actual != expected {
        return Err(format!("artifact filename census differs: {actual:?}").into());
    }
    let manifest: ArtifactManifest =
        serde_json::from_slice(&fs::read(directory.join("artifact-manifest.json"))?)?;
    if manifest.schema_version != ARTIFACT_SCHEMA_VERSION
        || manifest.files != expected
        || !manifest.serialized_single_process
    {
        return Err("artifact manifest schema or filename census differs".into());
    }
    let protocol = StudyProtocol::parse(&fs::read_to_string(directory.join("protocol.toml"))?)?;
    let fixtures: FixtureManifest =
        serde_json::from_slice(&fs::read(directory.join("fixture-manifest.json"))?)?;
    if protocol != StudyProtocol::load()? || fixtures != FixtureManifest::realize() {
        return Err("retained protocol or fixtures differ structurally from the study".into());
    }
    let rows = read_jsonl(&directory.join("raw-results.jsonl"))?;
    let replay = read_jsonl(&directory.join("replay-slice.jsonl"))?;
    let aggregates: Vec<PairwiseAggregate> =
        serde_json::from_slice(&fs::read(directory.join("aggregates.json"))?)?;
    verify_study_rows(&rows, &protocol, &fixtures)?;
    if manifest.study_rows != rows.len() || manifest.replay_rows != replay.len() {
        return Err("artifact manifest row recount differs".into());
    }
    assert_replay(&rows, &replay)?;
    if derive_pairwise(&rows)? != aggregates {
        return Err("retained aggregates differ from raw-row recount".into());
    }
    if fs::read_to_string(directory.join("report.md"))? != render_report(&rows, &aggregates) {
        return Err("retained report differs from parsed rows and aggregates".into());
    }
    Ok(())
}

/// Validates a publication or rendered report against a fresh full rerun.
fn verify_production_artifact_bundle(directory: &Path) -> Result<(), Box<dyn Error>> {
    validate_artifact_bundle(directory)?;
    let protocol = StudyProtocol::parse(&fs::read_to_string(directory.join("protocol.toml"))?)?;
    let fixtures: FixtureManifest =
        serde_json::from_slice(&fs::read(directory.join("fixture-manifest.json"))?)?;
    let rows = read_jsonl(&directory.join("raw-results.jsonl"))?;
    verify_production_rows(&rows, &protocol, &fixtures)?;
    Ok(())
}

fn read_jsonl(path: &Path) -> Result<Vec<RunRow>, Box<dyn Error>> {
    fs::read_to_string(path)?
        .lines()
        .map(|line| serde_json::from_str(line).map_err(Into::into))
        .collect()
}

#[cfg(test)]
#[path = "main/tests.rs"]
mod tests;
