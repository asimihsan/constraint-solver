// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Matched cost-free canonical pool measurements in one executable.
//!
//! Pass a named synthetic fixture or a file containing a serialized
//! `CandidateSelectionProblem`. Each invocation emits one JSON row. Compare
//! timing samples in alternating order and run heap samples in fresh processes.

#![allow(clippy::print_stdout, reason = "benchmark emits a typed JSON row")]

use std::{num::NonZeroUsize, time::Instant};

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend,
    component_prefix_study::{
        ComponentPrefixMeasurement, ComponentPrefixStop, solve_component_prefix_for_study,
    },
};
use constraint_solver_model::{
    BackendEvidence, CandidateSelectionAssignment, CandidateSelectionBackend as _,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest, CandidateSelectionProblem,
    CandidateSelectionSearchTermination, CandidateSelectionSearchWork,
    CandidateSelectionSolveRequest, CandidateSelectionStatus,
    CandidateSelectionTerminationDisposition, CpSolveBudget, ValidatedCandidateModel,
};
use serde::Serialize;

#[path = "component_prefix_cost/fixtures.rs"]
mod fixtures;

#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mechanism {
    Monolithic,
    Components,
}

#[derive(Clone, Copy)]
enum Measure {
    Timing,
    Heap,
}

#[derive(Eq, PartialEq, Serialize)]
struct Monolithic {
    assignments: Vec<CandidateSelectionAssignment>,
    observed: u64,
    stop: ComponentPrefixStop,
    work: CandidateSelectionSearchWork,
}

#[derive(Eq, PartialEq, Serialize)]
#[serde(tag = "mechanism", content = "result", rename_all = "snake_case")]
enum Solved {
    Monolithic(Monolithic),
    Components(ComponentPrefixMeasurement),
}

impl Solved {
    const fn stop(&self) -> ComponentPrefixStop {
        match self {
            Self::Monolithic(result) => result.stop,
            Self::Components(result) => result.stop,
        }
    }

    fn assignments(&self) -> &[CandidateSelectionAssignment] {
        match self {
            Self::Monolithic(result) => &result.assignments,
            Self::Components(result) => &result.assignments,
        }
    }

    const fn observed(&self) -> u64 {
        match self {
            Self::Monolithic(result) => result.observed,
            Self::Components(result) => result.merge_work.heap_pops,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Observation {
    TimingMicros(Vec<u128>),
    Heap {
        total_blocks: u64,
        total_bytes: u64,
        peak_bytes: usize,
    },
}

#[derive(Serialize)]
struct Row<'fixture> {
    fixture: &'fixture str,
    capacity: NonZeroUsize,
    mechanism: Mechanism,
    observation: Observation,
    result: Solved,
}

fn solve(
    problem: &CandidateSelectionProblem,
    capacity: NonZeroUsize,
    mechanism: Mechanism,
) -> Result<Solved, String> {
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).map_err(|error| error.to_string())?)
        .budget(CpSolveBudget::Unbounded)
        .pool(CandidateSelectionPoolRequest::new(
            capacity,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    match mechanism {
        Mechanism::Components => solve_component_prefix_for_study(request)
            .map(Solved::Components)
            .map_err(|error| error.to_string()),
        Mechanism::Monolithic => {
            let report = ConflictGraphCandidateSelectionBackend
                .solve_request(request)
                .into_pool_report();
            if !matches!(
                report.status(),
                CandidateSelectionStatus::Optimal | CandidateSelectionStatus::Infeasible
            ) {
                return Err(format!(
                    "monolithic reference did not finish: {:?}",
                    report.status()
                ));
            }
            let work = report
                .evidence()
                .iter()
                .find_map(|item| {
                    let BackendEvidence::CandidateSelectionSearchWork { work, .. } = item else {
                        return None;
                    };
                    Some(*work)
                })
                .ok_or_else(|| "monolithic reference omitted search work".to_owned())?;
            let termination = report
                .evidence()
                .iter()
                .find_map(|item| {
                    let BackendEvidence::CandidateSelectionSearchTermination {
                        disposition, ..
                    } = item
                    else {
                        return None;
                    };
                    Some(disposition)
                })
                .ok_or_else(|| "monolithic reference omitted its stop".to_owned())?;
            let stop = match termination {
                CandidateSelectionTerminationDisposition::Terminated(
                    CandidateSelectionSearchTermination::FrontierExhausted,
                ) => ComponentPrefixStop::Exhausted,
                CandidateSelectionTerminationDisposition::Terminated(
                    CandidateSelectionSearchTermination::GoalSatisfied,
                ) if capacity == NonZeroUsize::MIN => ComponentPrefixStop::FirstAssignment,
                CandidateSelectionTerminationDisposition::Terminated(
                    CandidateSelectionSearchTermination::GoalSatisfied,
                ) => ComponentPrefixStop::OmittedAssignment,
                unexpected @ (CandidateSelectionTerminationDisposition::NotStarted
                | CandidateSelectionTerminationDisposition::BackendFailed
                | CandidateSelectionTerminationDisposition::Terminated(
                    CandidateSelectionSearchTermination::AssignmentBudgetExhausted { .. }
                    | CandidateSelectionSearchTermination::SearchCycleBudgetExhausted { .. }
                    | CandidateSelectionSearchTermination::TimeBudgetExhausted { .. },
                )) => return Err(format!("unexpected monolithic stop: {unexpected:?}")),
            };
            let observed =
                u64::try_from(report.observed_count()).map_err(|error| error.to_string())?;
            let assignments = report
                .solutions()
                .iter()
                .map(|solution| solution.assignment.clone())
                .collect();
            Ok(Solved::Monolithic(Monolithic {
                assignments,
                observed,
                stop,
                work,
            }))
        }
    }
}

fn measured(
    run: impl Fn() -> Result<Solved, String>,
    measurement: Measure,
    repetitions: NonZeroUsize,
) -> Result<(Observation, Solved), String> {
    match measurement {
        Measure::Timing => {
            let reference = run()?;
            let mut samples = Vec::new();
            for _ in 0..repetitions.get() {
                let started = Instant::now();
                let sample = run()?;
                samples.push(started.elapsed().as_micros());
                if sample != reference {
                    return Err("repeated solve changed assignments, stop, or work".into());
                }
            }
            Ok((Observation::TimingMicros(samples), reference))
        }
        Measure::Heap => {
            if repetitions != NonZeroUsize::MIN {
                return Err("heap sampling needs a single solve in a fresh process".into());
            }
            let profiler = dhat::Profiler::builder().testing().build();
            let result = run()?;
            let heap = dhat::HeapStats::get();
            drop(profiler);
            Ok((
                Observation::Heap {
                    total_blocks: heap.total_blocks,
                    total_bytes: heap.total_bytes,
                    peak_bytes: heap.max_bytes,
                },
                result,
            ))
        }
    }
}

fn main() -> Result<(), String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [
        mechanism_arg,
        fixture,
        capacity_arg,
        measurement_arg,
        repetitions_arg,
    ] = args.as_slice()
    else {
        return Err("expected <monolithic|components> <fixture|problem.json> <capacity> <timing|heap> <repetitions>".into());
    };
    let mechanism = match mechanism_arg.as_str() {
        "monolithic" => Mechanism::Monolithic,
        "components" => Mechanism::Components,
        value => return Err(format!("unknown mechanism: {value}")),
    };
    let measurement = match measurement_arg.as_str() {
        "timing" => Measure::Timing,
        "heap" => Measure::Heap,
        value => return Err(format!("unknown measurement: {value}")),
    };
    let capacity = capacity_arg
        .parse()
        .map_err(|error| format!("capacity: {error}"))?;
    let repetitions = repetitions_arg
        .parse()
        .map_err(|error| format!("repetitions: {error}"))?;
    let problem = fixtures::load(fixture)?;
    let (observation, result) = measured(
        || solve(&problem, capacity, mechanism),
        measurement,
        repetitions,
    )?;

    let counterpart = match mechanism {
        Mechanism::Monolithic => Mechanism::Components,
        Mechanism::Components => Mechanism::Monolithic,
    };
    let control = solve(&problem, capacity, counterpart)?;
    if result.stop() != control.stop()
        || result.observed() != control.observed()
        || result.assignments() != control.assignments()
    {
        return Err("component and monolithic runs disagree on the ordered pool or stop".into());
    }
    println!(
        "{}",
        serde_json::to_string(&Row {
            fixture,
            capacity,
            mechanism,
            observation,
            result,
        })
        .map_err(|error| error.to_string())?
    );
    Ok(())
}
