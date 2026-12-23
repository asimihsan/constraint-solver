// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! CPU-profile entry point for the deterministic candidate catalog.

use std::{
    io::{self, Write as _},
    process::ExitCode,
};

fn main() -> ExitCode {
    match constraint_solver_cli::candidate_profile::run_from_env() {
        Ok(summary) => {
            let mut stdout = io::stdout().lock();
            if let Err(_write_error) = writeln!(stdout, "{}", summary.render()) {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            if let Err(_write_error) = writeln!(io::stderr(), "error: {error}") {
                return ExitCode::FAILURE;
            }
            ExitCode::FAILURE
        }
    }
}
