// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Writes the complete deterministic reconnaissance JSON and Markdown evidence.

use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use constraint_solver_example_lns_selector_study::reconnaissance::{
    checked_in_protocol, render_markdown, run_reconnaissance,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "usage: destroy_set_reconnaissance OUTPUT_DIRECTORY",
            )
        })?;
    fs::create_dir_all(&output)?;
    let protocol = checked_in_protocol()?;
    let report = run_reconnaissance(&protocol)?;
    let json = serde_json::to_string_pretty(&report)?;
    write_new(&output.join("reconnaissance.json"), json.as_bytes())?;
    write_new(
        &output.join("reconnaissance.md"),
        render_markdown(&report).as_bytes(),
    )?;
    Ok(())
}

fn write_new(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(contents)?;
    if !contents.ends_with(b"\n") {
        file.write_all(b"\n")?;
    }
    file.sync_all()
}
