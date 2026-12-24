// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Same-build proof work and solve-call timings for fixed branching controls.

#![allow(
    clippy::print_stdout,
    reason = "the comparison publishes readable observations"
)]
#![expect(
    clippy::expect_used,
    reason = "fixed controls must validate and prove results"
)]

use std::time::Instant;

use constraint_solver_conflict_graph_backend::branching_study::{
    BranchingStrategy, BranchingStudyProof, solve,
};
use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionBackend as _, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionProblem, CandidateSelectionSolveRequest,
    CpSolveBudget, SmallCandidateSelectionBackend, ValidatedCandidateModel,
};
use serde::Deserialize;
use serde_json::json;

const STRATEGIES: [BranchingStrategy; 5] = [
    BranchingStrategy::Canonical,
    BranchingStrategy::MinimumRemainingValues,
    BranchingStrategy::EffectiveDegree,
    BranchingStrategy::FailureWeightedEffectiveDegree,
    BranchingStrategy::LastConflict,
];
const SAMPLES: usize = 15;

#[derive(Deserialize)]
struct FixedControl {
    problem: CandidateSelectionProblem,
}

fn request(problem: &CandidateSelectionProblem) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("fixed control is valid"))
        .budget(CpSolveBudget::Unbounded)
        .build()
}

fn constrained_star() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("binary-star");
    for name in ["a", "b", "c", "d", "e", "f", "z"] {
        problem = problem.with_item(CandidateSelectionItem::new(
            name,
            ["a", "b"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    for leaf in ["a", "b", "c", "d", "e", "f"] {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new(leaf, "a"),
            CandidateRef::new("z", "a"),
        ));
    }
    problem
}

fn connected_skew() -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new("connected-mrv-skew");
    for name in ["a", "b", "c", "d", "e", "f"] {
        problem = problem.with_item(CandidateSelectionItem::new(
            name,
            ["a", "b", "c"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    for name in ["x", "y", "z"] {
        problem = problem.with_item(CandidateSelectionItem::new(
            name,
            ["a", "b"]
                .into_iter()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
    }
    for (left, right) in [("a", "b"), ("b", "c"), ("c", "d"), ("d", "e"), ("e", "f")] {
        problem = problem.with_conflict(CandidateConflict::new(
            CandidateRef::new(left, "c"),
            CandidateRef::new(right, "c"),
        ));
    }
    problem = problem.with_conflict(CandidateConflict::new(
        CandidateRef::new("f", "c"),
        CandidateRef::new("x", "a"),
    ));
    for (left, right) in [("x", "y"), ("y", "z"), ("z", "x")] {
        for value in ["a", "b"] {
            problem = problem.with_conflict(CandidateConflict::new(
                CandidateRef::new(left, value),
                CandidateRef::new(right, value),
            ));
        }
    }
    problem
}

fn main() {
    let lifted: FixedControl = serde_json::from_slice(include_bytes!(
        "../../../benchmarks/candidate-selection/mac-campaign/mac-lifted-five-cycle.json"
    ))
    .expect("versioned synthetic lifted odd-cycle control");
    for problem in [constrained_star(), connected_skew(), lifted.problem] {
        let oracle = SmallCandidateSelectionBackend
            .solve_request(request(&problem))
            .into_pool_report()
            .deterministic_projection();
        let expected = oracle
            .solutions
            .first()
            .map_or(BranchingStudyProof::FrontierInfeasible, |solution| {
                BranchingStudyProof::FrontierOptimal(Box::new(solution.clone()))
            });
        let count = u64::try_from(oracle.observed_solutions).expect("fixed oracle count");
        let controls = STRATEGIES.map(|strategy| {
            let report = solve(request(&problem), strategy).expect("fixed study completes");
            assert_eq!(report.proof, expected, "canonical proof");
            assert_eq!(
                report.traversal_work.completed_assignments, count,
                "every arm visits every feasible raw assignment once"
            );
            report
        });
        let mut elapsed = STRATEGIES.map(|_| Vec::new());
        let mut order = STRATEGIES.into_iter().enumerate().collect::<Vec<_>>();
        for _ in 0..SAMPLES {
            for &(index, strategy) in &order {
                let input = request(&problem);
                let start = Instant::now();
                let report = solve(input, strategy).expect("paired study completes");
                elapsed[index].push(start.elapsed().as_nanos());
                assert_eq!(report, controls[index], "same strategy is deterministic");
            }
            order.rotate_left(1);
        }
        for (report, solve_elapsed_ns) in controls.into_iter().zip(elapsed) {
            println!(
                "{}",
                json!({
                    "fixture": problem.name,
                    "report": report,
                    "solve_elapsed_ns": solve_elapsed_ns,
                })
            );
        }
    }
}
