// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Prints what each inference policy costs on each corpus family.
//!
//! The laws in `tests/propagation_separation_laws.rs` pin *that* the `!=`
//! families cannot separate the two policies and that the fan-out family can.
//! They cannot report the *size* of the separation or the wall clock it buys,
//! and a propagation decision needs both numbers in front of a reader. This
//! example runs both policies against the same checked-in synthetic inputs.
//!
//! ```text
//! cargo run --release -p constraint-solver-conflict-graph-backend \
//!   --example propagation_cost
//! ```

#![allow(
    clippy::print_stdout,
    reason = "a measurement example exists in order to print its measurement"
)]
#![expect(
    clippy::expect_used,
    reason = "the example must stop if a fixed corpus family cannot build"
)]

use std::{num::NonZeroUsize, time::Instant};

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
};
use constraint_solver_model::{
    BackendEvidence, CandidateSelectionBackend as _, CandidateSelectionPoolReport,
    CandidateSelectionProblem, CandidateSelectionSearchWork, CandidateSelectionSolveRequest,
    CpSolveBudget, ValidatedCandidateModel,
};

#[path = "../tests/support/families.rs"]
mod families;

use families::{Family, RandomBinaryCsp, fixed_binary_csp};

/// Timed repetitions per measured point.
const REPETITIONS: usize = 9;

/// Untimed repetitions run before any timing starts, for each policy.
///
/// Without them the first policy measured pays for a cold instruction cache
/// and a cold allocator on a process that has done nothing else yet, and the
/// difference between the two columns is partly that.
const WARM_UP: usize = 3;

/// Index of the median of [`REPETITIONS`] sorted samples. Written out rather
/// than divided, so the reported statistic is stated rather than recomputed by
/// a reader from a constant.
const MEDIAN_INDEX: usize = 4;

/// One measured point.
///
/// Microseconds are the reported unit: an integer the machine measured, rather
/// than a rounded float that invites a digit nothing supports.
struct Measurement {
    median_micros: u128,
    work: CandidateSelectionSearchWork,
    /// Whether the instance has a solution at all. A family that both policies
    /// refute is a fine work discriminator and a useless result discriminator:
    /// over-pruning cannot lose a solution that does not exist.
    status: constraint_solver_model::CandidateSelectionStatus,
}

fn solve_once(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    policy: InferencePolicy,
) -> CandidateSelectionPoolReport {
    ConflictGraphCandidateSelectionBackend::with_inference(policy)
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid model"))
                .budget(CpSolveBudget::Unbounded)
                .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
                    requested,
                    constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                ))
                .build(),
        )
        .into_pool_report()
}

/// Measures both policies on one problem, warmed and interleaved.
///
/// Blocking all of one policy's runs before the other's makes the two medians
/// observe systematically different machine states — a cold cache at the start,
/// a different frequency by the end — and the difference between the columns
/// is then partly the order. Alternating the two, after warming both, removes
/// that: any drift over the measurement window lands on both columns equally.
fn measure_pair(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
) -> (Measurement, Measurement) {
    let policies = [
        InferencePolicy::SingletonClosure,
        InferencePolicy::MaintainingArcConsistency,
    ];
    for policy in policies {
        for _ in 0..WARM_UP {
            let _warm = solve_once(problem, requested, policy);
        }
    }
    let mut samples = [
        Vec::with_capacity(REPETITIONS),
        Vec::with_capacity(REPETITIONS),
    ];
    let mut last: [Option<CandidateSelectionPoolReport>; 2] = [None, None];
    for _ in 0..REPETITIONS {
        for (slot, policy) in policies.into_iter().enumerate() {
            let started = Instant::now();
            let report = solve_once(problem, requested, policy);
            samples[slot].push(started.elapsed().as_micros());
            last[slot] = Some(report);
        }
    }
    let mut measured = samples.into_iter().zip(last).map(|(mut taken, last_run)| {
        taken.sort_unstable();
        let report = last_run.expect("at least one repetition");
        Measurement {
            median_micros: taken[MEDIAN_INDEX],
            work: work(&report),
            status: report.status(),
        }
    });
    let closure = measured.next().expect("the closure measurement");
    let arc = measured.next().expect("the arc measurement");
    (closure, arc)
}

fn work(report: &CandidateSelectionPoolReport) -> CandidateSelectionSearchWork {
    report
        .evidence()
        .iter()
        .find_map(|evidence| {
            if let BackendEvidence::CandidateSelectionSearchWork { work, .. } = evidence {
                return Some(*work);
            }
            None
        })
        .expect("a terminated search publishes work counters")
}

/// Names a status without leaning on `Debug`, which is not an output format.
fn status_label(status: constraint_solver_model::CandidateSelectionStatus) -> &'static str {
    match status {
        constraint_solver_model::CandidateSelectionStatus::Optimal => "Optimal",
        constraint_solver_model::CandidateSelectionStatus::Feasible => "Feasible",
        constraint_solver_model::CandidateSelectionStatus::Infeasible => "Infeasible",
        constraint_solver_model::CandidateSelectionStatus::Unknown => "Unknown",
        constraint_solver_model::CandidateSelectionStatus::Unsupported { .. } => "Unsupported",
    }
}

fn row(name: &str, problem: &CandidateSelectionProblem, requested: NonZeroUsize) {
    let (closure, arc) = measure_pair(problem, requested);
    // One status column is printed, so the two must be checked to agree.
    // Otherwise a policy that changed the answer on some row would produce a
    // table that looks entirely normal.
    assert!(
        closure.status == arc.status,
        "{name}: the two policies disagreed on status ({} against {})",
        status_label(closure.status),
        status_label(arc.status)
    );
    println!(
        "| {name} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
        status_label(closure.status),
        closure.work.branching_cycles,
        arc.work.branching_cycles,
        closure.work.propagation_cycles,
        arc.work.propagation_cycles,
        closure.median_micros,
        arc.median_micros,
        arc.work.arc_revisions,
        closure.work.removed_values,
        arc.work.removed_values,
    );
}

fn main() {
    println!(
        "| family | status | FC branch | AC branch | FC propagate | AC propagate | FC us | AC us | AC arc revisions | FC removals | AC removals |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    for Family {
        problem,
        exhaustive_request,
    } in families::pure_not_equals()
    {
        let name = problem.name.clone();
        row(&name, &problem, exhaustive_request);
    }
    // K=1: this backend stops at its first solution when no objective is
    // declared, so these are first-solution runs, not exhaustive ones. The
    // label says so, because a node count read as exhaustive is a different
    // measurement.
    for size in [8_usize, 10, 12] {
        let problem = families::queens(size);
        let name = format!("{} (K=1, first solution)", problem.name);
        row(&name, &problem, NonZeroUsize::MIN);
    }
    // Also K=1, and also first-solution runs.
    for (items, domain, density_percent) in [(12_usize, 8_usize, 50_u64), (15, 8, 60)] {
        for fan_out in 1..=6_usize {
            let spec = RandomBinaryCsp {
                name: "random-binary",
                items,
                domain,
                density_percent,
                fan_out,
                seed: 238,
            };
            let problem = fixed_binary_csp(spec);
            row(
                &format!(
                    "random-binary n{items} d{domain} p{density_percent} fan-out {fan_out} (K=1)"
                ),
                &problem,
                NonZeroUsize::MIN,
            );
        }
    }
}
