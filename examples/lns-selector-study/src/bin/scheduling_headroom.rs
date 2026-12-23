// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Writes the complete deterministic scheduling headroom JSON and Markdown evidence.

use std::io;
use std::path::PathBuf;

use constraint_solver_example_lns_selector_study::scheduling_headroom::{
    checked_in_protocol, publish_headroom_probe, run_headroom_probe,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "usage: scheduling_headroom OUTPUT_DIRECTORY",
            )
        })?;
    let protocol = checked_in_protocol()?;
    let report = run_headroom_probe(&protocol)?;
    publish_headroom_probe(&output, &report)?;
    Ok(())
}
