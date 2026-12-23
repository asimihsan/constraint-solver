// Copyright 2025 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Standalone runner for the diagram-shaped synthetic proof fixture.

use std::{
    error::Error,
    io::{self, Write as _},
};

fn main() -> Result<(), Box<dyn Error>> {
    let report = constraint_solver_example_diagram_synthetic::diagram_proof_report()?;
    let stdout = io::stdout();
    let mut stdout_lock = stdout.lock();
    serde_json::to_writer_pretty(&mut stdout_lock, &report)?;
    writeln!(stdout_lock)?;
    Ok(())
}
