// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Conformance between the scheduling study command and a fresh replay.

use std::{fs, process::Command};

use constraint_solver_example_lns_selector_study::scheduling_headroom::{
    Classification, HeadroomStudyReport, checked_in_protocol, render_markdown, run_headroom_probe,
    validate_rows,
};

#[test]
fn generated_artifact_matches_a_fresh_complete_probe() -> Result<(), Box<dyn std::error::Error>> {
    let protocol = checked_in_protocol()?;
    assert_eq!(protocol.version(), "scheduling-headroom-study-v1");
    let scratch = tempfile::tempdir()?;
    let bundle = scratch.path().join("headroom");
    let result = Command::new(env!("CARGO_BIN_EXE_scheduling_headroom"))
        .arg(&bundle)
        .output()?;
    assert!(
        result.status.success(),
        "headroom command failed: {}",
        String::from_utf8_lossy(&result.stderr),
    );
    let checked: HeadroomStudyReport =
        serde_json::from_slice(&fs::read(bundle.join("scheduling-headroom.json"))?)?;
    assert_eq!(checked.rows.len(), 1_536);
    assert_eq!(checked.rows.len(), protocol.expected_rows());
    assert_eq!(validate_rows(&protocol, &checked.rows).as_slice(), []);
    let analysis = &checked.analysis;
    assert!(matches!(
        analysis.classification,
        Classification::Headroom | Classification::NoHeadroom
    ));
    assert_eq!(analysis.groups.len(), 12);
    assert!(analysis.diagnostics.is_empty());
    assert_eq!(analysis.bootstrap_resamples, 20_000);
    assert!(analysis.bootstrap_lower_bound_basis_points.is_some());
    assert!(analysis.bootstrap_rng.is_some());
    assert_eq!(
        fs::read_to_string(bundle.join("scheduling-headroom.md"))?
            .trim_end(),
        render_markdown(&checked.analysis).trim_end(),
    );
    assert_eq!(checked, run_headroom_probe(&protocol)?);
    Ok(())
}
