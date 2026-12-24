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
    let mut args = env::args_os().skip(1).peekable();
    let canonical = args
        .peek()
        .is_some_and(|argument| argument == "--canonical-json");
    if canonical {
        args.next();
    }
    match constraint_solver_cli::profile_workload::parse_args(args)
        .and_then(constraint_solver_cli::profile_workload::prepare_registered_workload)
        .and_then(constraint_solver_cli::profile_workload::PreparedRegisteredWorkload::run)
    {
        Ok(result) if canonical => {
            serde_json::to_value(result).map_or(ExitCode::FAILURE, |mut value| {
                // Match the reproducible measurement digest across serde feature sets.
                value.sort_all_objects();
                if serde_json::to_writer(io::stdout().lock(), &value).is_ok() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }
            })
        }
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
