// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Checked process-level matrix runner for the pool-retention study.

use std::{
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use super::{Coordinates, Family, MeasurementKind, Mechanism, Row};
use constraint_solver_model::CandidateSelectionPoolPolicy;

#[path = "verification.rs"]
mod verification;

const CAPACITIES: [usize; 6] = [1, 2, 4, 8, 16, 32];
const SWEEP_COUNT: u32 = 2;

/// Runs the complete typed measurement matrix into a new directory.
#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent example is the matrix runner's public entry point"
)]
pub(super) fn run() -> Result<(), String> {
    let mut arguments = std::env::args().skip(1);
    if arguments.next().as_deref() != Some("--matrix") {
        return Err("matrix runner requires --matrix <new-output-directory>".into());
    }
    let output = PathBuf::from(
        arguments
            .next()
            .ok_or("matrix runner requires an output directory")?,
    );
    if arguments.next().is_some() {
        return Err("matrix runner accepts exactly one output directory".into());
    }
    create_exclusive_directory(&output).map_err(|error| {
        format!(
            "create new matrix output directory {}: {error}",
            output.display()
        )
    })?;

    let executable =
        std::env::current_exe().map_err(|error| format!("current executable: {error}"))?;
    let expected = coordinates_in_execution_order();
    let mut rows = Vec::with_capacity(expected.len());
    for (row_index, coordinates) in expected.iter().enumerate() {
        let measured = run_one(&executable, coordinates)?;
        write_new(
            &output.join(format!("row-{row_index:04}.json")),
            &measured.stdout,
        )?;
        write_new(
            &output.join(format!("row-{row_index:04}.stderr.txt")),
            &measured.stderr,
        )?;
        if !measured.status.success() {
            return Err(format!(
                "measurement {coordinates:?} exited with {}: {}",
                measured.status,
                String::from_utf8_lossy(&measured.stderr)
            ));
        }
        let row = serde_json::from_slice::<Row>(&measured.stdout)
            .map_err(|error| format!("row {row_index} JSON: {error}"))?;
        if row.coordinates != *coordinates {
            return Err(format!(
                "row {row_index} coordinates disagree: expected {:?}, got {:?}",
                coordinates, row.coordinates
            ));
        }
        rows.push(row);
    }
    verification::verify_matrix(&rows, &expected)?;
    Ok(())
}

#[expect(
    clippy::create_dir,
    reason = "the matrix must refuse an existing directory rather than overwrite it"
)]
fn create_exclusive_directory(path: &Path) -> std::io::Result<()> {
    fs::create_dir(path)
}

struct ProcessOutput {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    status: std::process::ExitStatus,
}

fn run_one(executable: &Path, coordinates: &Coordinates) -> Result<ProcessOutput, String> {
    let mut command = Command::new("/usr/bin/time");
    if cfg!(target_os = "macos") {
        command.arg("-l");
    } else {
        command.arg("-v");
    }
    let output = command
        .arg(executable)
        .args(coordinate_arguments(coordinates))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|error| format!("run {coordinates:?}: {error}"))?;
    Ok(ProcessOutput {
        stdout: output.stdout,
        stderr: output.stderr,
        status: output.status,
    })
}

fn coordinate_arguments(coordinates: &Coordinates) -> [String; 8] {
    [
        family_name(coordinates.family).to_owned(),
        coordinates.capacity.to_string(),
        policy_name(coordinates.policy).to_owned(),
        mechanism_name(coordinates.mechanism).to_owned(),
        measurement_name(coordinates.measurement).to_owned(),
        coordinates.repetitions.to_string(),
        coordinates.sweep.to_string(),
        coordinates.execution_order.to_string(),
    ]
}

#[expect(
    clippy::excessive_nesting,
    reason = "the matrix explicitly enumerates each typed study coordinate"
)]
fn coordinates_in_execution_order() -> Vec<Coordinates> {
    let mut coordinates = Vec::new();
    let mut execution_order = 0;
    for sweep in 0..SWEEP_COUNT {
        let policies = if sweep == 0 {
            [
                CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                CandidateSelectionPoolPolicy::AssignmentCoverage,
            ]
        } else {
            [
                CandidateSelectionPoolPolicy::AssignmentCoverage,
                CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            ]
        };
        let mechanisms = if sweep == 0 {
            [Mechanism::Original, Mechanism::Incremental]
        } else {
            [Mechanism::Incremental, Mechanism::Original]
        };
        for mechanism in mechanisms {
            for family in [Family::Equal, Family::Mixed, Family::Tuple] {
                for capacity in CAPACITIES {
                    for (measurement, repetitions) in
                        [(MeasurementKind::Timing, 9), (MeasurementKind::Heap, 1)]
                    {
                        for policy in policies {
                            coordinates.push(Coordinates {
                                family,
                                capacity: std::num::NonZeroUsize::new(capacity)
                                    .expect("study capacities are positive"),
                                policy,
                                mechanism,
                                measurement,
                                repetitions: std::num::NonZeroUsize::new(repetitions)
                                    .expect("study repetitions are positive"),
                                items: 6,
                                domain: 3,
                                sweep,
                                execution_order,
                            });
                            execution_order += 1;
                        }
                    }
                }
            }
        }
    }
    coordinates
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("create {}: {error}", path.display()))?;
    file.write_all(bytes)
        .map_err(|error| format!("write {}: {error}", path.display()))
}

const fn family_name(family: Family) -> &'static str {
    match family {
        Family::Equal => "equal",
        Family::Mixed => "mixed",
        Family::Tuple => "tuple",
    }
}

const fn policy_name(policy: CandidateSelectionPoolPolicy) -> &'static str {
    match policy {
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder => "canonical",
        CandidateSelectionPoolPolicy::AssignmentCoverage => "coverage",
    }
}

const fn measurement_name(measurement: MeasurementKind) -> &'static str {
    match measurement {
        MeasurementKind::Timing => "timing",
        MeasurementKind::Heap => "heap",
    }
}

const fn mechanism_name(mechanism: Mechanism) -> &'static str {
    match mechanism {
        Mechanism::Original => "original",
        Mechanism::Incremental => "incremental",
    }
}
