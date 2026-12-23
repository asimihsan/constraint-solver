// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! DHAT heap-profiling harness for the constraint solver.
//!
//! Runs either a fixed deterministic **LNS** workload (with no arguments) or a
//! selected deterministic candidate-selection workload (with candidate profile
//! arguments) under the DHAT allocator. It writes `dhat-heap.json`, viewable at
//! the DHAT web viewer
//! (<https://nnethercote.github.io/dh_view/dh_view.html>).
//!
//! The default workload is one seeded `run_comparison_case` over the euclidean-TSP domain
//! — the same `run_lns` path that `compare-operator-policies` and production
//! consumers exercise. This matters: the example `proof_report()` entry points go
//! through `run_search`, a *different* path whose `TraceRecorder` allocates an
//! unbounded event trace that `run_lns` never touches. Profiling the examples
//! therefore reports allocation that no production solve performs. Keep this
//! harness on the LNS path so `dhat-heap.json` reflects real hot-loop allocation.
//!
//! Built only with `--features dhat-heap-profiler` via the dedicated
//! `dhat-heap-profile` bin, so the shipped `constraint-solver-cli` binary never
//! carries the profiling allocator. Cross-platform (pure-Rust dhat); runs on the
//! Linux and macOS. Run it from the workspace root with:
//!
//! ```sh
//! cargo run --locked --release -p constraint-solver-cli --features dhat-heap-profiler --bin dhat-heap-profile
//! ```
//!
//! Knobs: `CONSTRAINT_SOLVER_DHAT_HEAP_PATH` (output; default `dhat-heap.json` in
//! the cwd) and `CONSTRAINT_SOLVER_DHAT_ITERATIONS` (LNS iterations; default 20000).

use std::{
    io::{self, Write as _},
    process::ExitCode,
};

use constraint_solver_policy_comparison::{PolicyChoice, run_comparison_case, tsp};

/// Instance seed and size of the profiled domain: matches the
/// `tier-a:euclidean-tsp:n48` comparison fixture.
const INSTANCE_SEED: u64 = 9002;
const INSTANCE_SIZE: usize = 48;
/// Run seed for the profiled case (a protocol seed from `ucb-comparison-v1`).
const RUN_SEED: u64 = 7;
const DEFAULT_ITERATIONS: u64 = 20_000;

#[cfg(not(target_arch = "wasm32"))]
#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

fn main() -> ExitCode {
    match run_selected_workload() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            write_error(&error);
            ExitCode::FAILURE
        }
    }
}

fn run_selected_workload() -> Result<(), String> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if matches!(
        arguments.first().and_then(|value| value.to_str()),
        Some(
            "nqueens-permutation"
                | "graph-colouring"
                | "employee-scheduling"
                | "candidate-selection",
        )
    ) {
        let prepared = constraint_solver_cli::profile_workload::parse_args(arguments)
            .and_then(constraint_solver_cli::profile_workload::prepare_registered_workload)
            .map_err(|error| error.to_string())?;
        #[cfg(not(target_arch = "wasm32"))]
        let _heap_profiler = start_heap_profiler();
        #[cfg(target_arch = "wasm32")]
        start_heap_profiler();
        let result = prepared.run().map_err(|error| error.to_string())?;
        let result_json = serde_json::to_string(&result).map_err(|error| error.to_string())?;
        writeln!(io::stdout().lock(), "{result_json}").map_err(|error| error.to_string())?;
        std::hint::black_box(result);
        return Ok(());
    }
    if !arguments.is_empty() {
        let prepared = constraint_solver_cli::candidate_profile::parse_args(arguments)
            .map_err(|error| error.to_string())?
            .prepare()
            .map_err(|error| error.to_string())?;
        // Candidate fixture/backend preparation is intentionally outside the DHAT
        // lifetime so allocation evidence matches Criterion's measured solve loop.
        #[cfg(not(target_arch = "wasm32"))]
        let _heap_profiler = start_heap_profiler();
        #[cfg(target_arch = "wasm32")]
        start_heap_profiler();
        let summary = prepared.run().map_err(|error| error.to_string())?;
        std::hint::black_box(summary);
        return Ok(());
    }

    // The legacy LNS mode retains its historical whole-workload DHAT boundary.
    #[cfg(not(target_arch = "wasm32"))]
    let _heap_profiler = start_heap_profiler();
    #[cfg(target_arch = "wasm32")]
    start_heap_profiler();
    run_lns_workload()
}

#[cfg(not(target_arch = "wasm32"))]
fn start_heap_profiler() -> dhat::Profiler {
    let mut builder = dhat::Profiler::builder();
    if let Some(path) = std::env::var_os("CONSTRAINT_SOLVER_DHAT_HEAP_PATH") {
        builder = builder.file_name(std::path::PathBuf::from(path));
    }
    builder.build()
}

#[cfg(target_arch = "wasm32")]
const fn start_heap_profiler() {}

/// One deterministic seeded LNS run under the default (UCB) selection policy.
fn run_lns_workload() -> Result<(), String> {
    let iterations = std::env::var("CONSTRAINT_SOLVER_DHAT_ITERATIONS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_ITERATIONS);
    let domain = tsp::generate(INSTANCE_SEED, INSTANCE_SIZE);
    let outcome = run_comparison_case(&domain, PolicyChoice::Ucb, RUN_SEED, iterations)
        .map_err(|error| error.to_string())?;
    // Observe the outcome so the optimizer cannot elide the solve.
    std::hint::black_box(&outcome);
    Ok(())
}

fn write_error(error: &str) {
    let stderr = io::stderr();
    let mut stderr_lock = stderr.lock();
    match writeln!(stderr_lock, "error: {error}") {
        Ok(()) => {}
        Err(_write_error) => {}
    }
}
