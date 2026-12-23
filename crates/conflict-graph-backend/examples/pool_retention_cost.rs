// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! One independently checkable pool-cost measurement per process.
//!
//! Run the same release executable with each family (`equal`, `mixed`, `tuple`),
//! capacity (1, 2, 4, 8, 16, 32), policy (`canonical`, `coverage`), mechanism
//! (`original`, `incremental`), and measurement (`timing`, `heap`). Timing uses
//! the inactive DHAT allocator wrapper, not a
//! profiler; it is comparative wall time, not production latency. Heap mode
//! profiles the first and only solve. The six-item, three-value fixture is an explicit
//! study coordinate, not a solver default. Output retains all coordinates.
//!
//! ```text
//! cargo run --release -p constraint-solver-conflict-graph-backend \
//!   --features retention-study --example pool_retention_cost \
//!   -- equal 8 coverage incremental timing 9 0 0
//! ```

#![allow(
    clippy::print_stdout,
    reason = "measurement CLI emits one typed JSON row"
)]
#![expect(
    clippy::expect_used,
    reason = "fixed measurement fixtures must validate"
)]

use std::{num::NonZeroUsize, time::Instant};

use constraint_solver_conflict_graph_backend::ConflictGraphCandidateSelectionBackend;
use constraint_solver_model::{
    AssignmentCoverageStudyMechanism, BackendEvidence, CandidateCost, CandidateCostSource,
    CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionPoolPolicy, CandidateSelectionPoolReport, CandidateSelectionPoolRequest,
    CandidateSelectionPoolStatus, CandidateSelectionProblem, CandidateSelectionSearchWork,
    CandidateSelectionSolveRequest, CandidateSelectionStatus, CandidateTupleCost, CpSolveBudget,
    FeatureKey, ValidatedCandidateModel,
};
use serde::{Deserialize, Serialize};

#[path = "pool_retention_cost/matrix.rs"]
mod matrix;
#[path = "pool_retention_cost/metrics.rs"]
mod metrics;

#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum Family {
    Equal,
    Mixed,
    Tuple,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum MeasurementKind {
    Timing,
    Heap,
}

/// Serde-facing coordinate for the non-Serde model study mechanism.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum Mechanism {
    Original,
    Incremental,
}

impl From<Mechanism> for AssignmentCoverageStudyMechanism {
    fn from(mechanism: Mechanism) -> Self {
        match mechanism {
            Mechanism::Original => Self::OriginalReference,
            Mechanism::Incremental => Self::Incremental,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Coordinates {
    family: Family,
    capacity: NonZeroUsize,
    policy: CandidateSelectionPoolPolicy,
    mechanism: Mechanism,
    measurement: MeasurementKind,
    repetitions: NonZeroUsize,
    items: usize,
    domain: usize,
    sweep: u32,
    execution_order: usize,
}

impl Coordinates {
    fn parse() -> Result<Self, String> {
        let arguments = std::env::args().skip(1).collect::<Vec<_>>();
        if arguments.len() != 8 {
            return Err("expected: <equal|mixed|tuple> <capacity> <canonical|coverage> <original|incremental> <timing|heap> <repetitions> <sweep> <execution-order>".into());
        }
        Ok(Self {
            family: match arguments[0].as_str() {
                "equal" => Family::Equal,
                "mixed" => Family::Mixed,
                "tuple" => Family::Tuple,
                value => return Err(format!("unknown family: {value}")),
            },
            capacity: arguments[1]
                .parse()
                .map_err(|error| format!("capacity: {error}"))?,
            policy: match arguments[2].as_str() {
                "canonical" => CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                "coverage" => CandidateSelectionPoolPolicy::AssignmentCoverage,
                value => return Err(format!("unknown policy: {value}")),
            },
            mechanism: match arguments[3].as_str() {
                "original" => Mechanism::Original,
                "incremental" => Mechanism::Incremental,
                value => return Err(format!("unknown mechanism: {value}")),
            },
            measurement: match arguments[4].as_str() {
                "timing" => MeasurementKind::Timing,
                "heap" => MeasurementKind::Heap,
                value => return Err(format!("unknown measurement: {value}")),
            },
            repetitions: arguments[5]
                .parse()
                .map_err(|error| format!("repetitions: {error}"))?,
            items: 6,
            domain: 3,
            sweep: arguments[6]
                .parse()
                .map_err(|error| format!("sweep: {error}"))?,
            execution_order: arguments[7]
                .parse()
                .map_err(|error| format!("execution order: {error}"))?,
        })
    }

    fn fixture(&self) -> CandidateSelectionProblem {
        let mut problem = CandidateSelectionProblem::new("pool-retention-cost");
        for item in 0..self.items {
            problem = problem.with_item(CandidateSelectionItem::new(
                format!("i{item}"),
                (0..self.domain)
                    .map(|value| CandidateSelectionCandidate::new(format!("c{value}")))
                    .collect(),
            ));
            for value in 0..self.domain {
                // Positive equal costs force an objective-bearing traversal,
                // avoiding a first-feasible shortcut in the equal family.
                let cost = match self.family {
                    Family::Equal | Family::Tuple => 1,
                    Family::Mixed => i64::try_from(value).expect("three-value domain"),
                };
                problem = problem.with_cost(CandidateCost::new(
                    CandidateRef::new(format!("i{item}"), format!("c{value}")),
                    FeatureKey::from(format!("unary-{item}-{value}")),
                    1,
                    cost,
                    "study unary cost",
                ));
            }
        }
        if matches!(self.family, Family::Tuple) {
            for left in 0..self.items {
                for right in (left + 1)..self.items {
                    for value in 0..self.domain {
                        problem = problem.with_tuple_cost(
                            CandidateTupleCost::builder()
                                .candidates([
                                    CandidateRef::new(format!("i{left}"), format!("c{value}")),
                                    CandidateRef::new(format!("i{right}"), format!("c{value}")),
                                ])
                                .feature(format!("tuple-{left}-{right}-{value}"))
                                .weight(1)
                                .value(1)
                                .description("equal-value pair cost")
                                .sources([CandidateCostSource::new("same-valued-item-pair-study")])
                                .build(),
                        );
                    }
                }
            }
        }
        problem
    }
}

fn solve(
    coordinates: &Coordinates,
    problem: &CandidateSelectionProblem,
) -> CandidateSelectionPoolReport {
    ConflictGraphCandidateSelectionBackend
        .solve_request_for_retention_study(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid study model"))
                .budget(CpSolveBudget::Unbounded)
                .pool(CandidateSelectionPoolRequest::new(
                    coordinates.capacity,
                    coordinates.policy,
                ))
                .build(),
            coordinates.mechanism.into(),
        )
        .into_pool_report()
}

#[derive(Clone, Deserialize, Serialize)]
struct Row {
    coordinates: Coordinates,
    observations: Observations,
    status: CandidateSelectionStatus,
    pool_status: CandidateSelectionPoolStatus,
    work: CandidateSelectionSearchWork,
    quality: metrics::Quality,
}

#[derive(Clone, Deserialize, Serialize)]
enum Observations {
    InactiveAllocatorWrapperTiming {
        warmup_solves: usize,
        elapsed_micros: Vec<u128>,
    },
    Heap {
        total_blocks: u64,
        total_bytes: u64,
        peak_bytes: usize,
    },
}

struct Measured {
    observations: Observations,
    report: CandidateSelectionPoolReport,
}

fn work(report: &CandidateSelectionPoolReport) -> Result<CandidateSelectionSearchWork, String> {
    report
        .evidence()
        .iter()
        .find_map(|evidence| {
            let BackendEvidence::CandidateSelectionSearchWork { work, .. } = evidence else {
                return None;
            };
            Some(*work)
        })
        .ok_or_else(|| "solver did not report completed search work".into())
}

fn measure(
    coordinates: &Coordinates,
    problem: &CandidateSelectionProblem,
) -> Result<Measured, String> {
    match coordinates.measurement {
        MeasurementKind::Timing => {
            let reference = solve(coordinates, problem);
            let reference_work = work(&reference)?;
            let mut elapsed_micros = Vec::new();
            for _ in 0..coordinates.repetitions.get() {
                let started = Instant::now();
                let result = solve(coordinates, problem);
                elapsed_micros.push(started.elapsed().as_micros());
                if result.solutions() != reference.solutions()
                    || result.status() != reference.status()
                    || result.pool_status() != reference.pool_status()
                    || work(&result)? != reference_work
                {
                    return Err(
                        "repeated solve changed solutions, status, or deterministic work".into(),
                    );
                }
            }
            Ok(Measured {
                observations: Observations::InactiveAllocatorWrapperTiming {
                    warmup_solves: 1,
                    elapsed_micros,
                },
                report: reference,
            })
        }
        MeasurementKind::Heap => {
            if coordinates.repetitions.get() != 1 {
                return Err("heap mode requires one repetition per fresh process".into());
            }
            let profiler = dhat::Profiler::builder().testing().build();
            let result = solve(coordinates, problem);
            let heap = dhat::HeapStats::get();
            drop(profiler);
            Ok(Measured {
                observations: Observations::Heap {
                    total_blocks: heap.total_blocks,
                    total_bytes: heap.total_bytes,
                    peak_bytes: heap.max_bytes,
                },
                report: result,
            })
        }
    }
}

fn main() -> Result<(), String> {
    if std::env::args().nth(1).as_deref() == Some("--matrix") {
        return matrix::run();
    }
    let coordinates = Coordinates::parse()?;
    let problem = coordinates.fixture();
    let measured = measure(&coordinates, &problem)?;
    let quality = metrics::quality(&measured.report, &coordinates)?;
    let row = Row {
        work: work(&measured.report)?,
        status: measured.report.status(),
        pool_status: measured.report.pool_status(),
        coordinates,
        observations: measured.observations,
        quality,
    };
    println!(
        "{}",
        serde_json::to_string(&row).map_err(|error| error.to_string())?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coordinates(family: Family, policy: CandidateSelectionPoolPolicy) -> Coordinates {
        Coordinates {
            family,
            capacity: NonZeroUsize::new(8).expect("positive study capacity"),
            policy,
            mechanism: Mechanism::Incremental,
            measurement: MeasurementKind::Timing,
            repetitions: NonZeroUsize::MIN,
            items: 6,
            domain: 3,
            sweep: 0,
            execution_order: 0,
        }
    }

    #[test]
    fn independent_checker_accepts_each_fixture_and_policy() {
        for family in [Family::Equal, Family::Mixed, Family::Tuple] {
            for policy in [
                CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                CandidateSelectionPoolPolicy::AssignmentCoverage,
            ] {
                let coordinates = coordinates(family, policy);
                let report = solve(&coordinates, &coordinates.fixture());
                metrics::quality(&report, &coordinates).expect("independent objective agrees");
            }
        }
    }

    #[test]
    fn independent_checker_rejects_wrong_objective_semantics() {
        let mut coordinates = coordinates(
            Family::Equal,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        );
        let report = solve(&coordinates, &coordinates.fixture());
        coordinates.family = Family::Mixed;
        assert!(
            metrics::quality(&report, &coordinates).is_err(),
            "equal-cost results must not pass a mixed-cost objective checker"
        );
    }
}
