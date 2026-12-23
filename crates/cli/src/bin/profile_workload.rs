// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Ordinary final binary for registered CPU/memory workloads.

use std::{
    env,
    io::{self, Write as _},
    process::ExitCode,
};

fn main() -> ExitCode {
    match constraint_solver_cli::profile_workload::parse_args(env::args_os().skip(1))
        .and_then(constraint_solver_cli::profile_workload::prepare_registered_workload)
        .and_then(constraint_solver_cli::profile_workload::PreparedRegisteredWorkload::run)
    {
        Ok(result) => serde_json::to_string(&result).map_or(ExitCode::FAILURE, |json| {
            match writeln!(io::stdout().lock(), "{json}") {
                Ok(()) => ExitCode::SUCCESS,
                Err(_) => ExitCode::FAILURE,
            }
        }),
        Err(error) => {
            if let Err(_write_error) = writeln!(io::stderr().lock(), "error: {error}") {}
            ExitCode::FAILURE
        }
    }
}
