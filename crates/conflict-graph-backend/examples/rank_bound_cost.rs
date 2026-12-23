// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Same-build scored canonical pool comparison. This measures search and its
//! evidence construction on matched requests, rather than product latency.
//! Pass `process <fixture> <strategy> <repetitions>` to run one arm in a fresh
//! process. The JSON row includes the report and Linux peak resident memory.

#![allow(clippy::print_stdout, reason = "benchmark emits readable JSON rows")]
#![expect(clippy::expect_used, reason = "fixed study coordinates must validate")]

use std::{num::NonZeroUsize, time::Instant};

use constraint_solver_conflict_graph_backend::rank_bound_study::{
    RankBoundStrategy, RankBoundStudyReport, solve,
};
use constraint_solver_model::{
    CandidateCost, CandidateCostSource, CandidateRef, CandidateSelectionCandidate,
    CandidateSelectionItem, CandidateSelectionPoolPolicy, CandidateSelectionPoolRequest,
    CandidateSelectionProblem, CandidateSelectionSolveRequest, CandidateTupleCost, CpSolveBudget,
    ValidatedCandidateModel,
};
use serde_json::json;

#[derive(Clone, Copy, Debug)]
enum Fixture {
    SeparatedUnary,
    TiedUnary,
    WeakTupleBound,
}

impl Fixture {
    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "separated-unary" => Ok(Self::SeparatedUnary),
            "tied-unary" => Ok(Self::TiedUnary),
            "weak-tuple-bound" => Ok(Self::WeakTupleBound),
            _ => Err(format!("unknown rank bound fixture {name:?}")),
        }
    }
}

const CHOICES: [&str; 3] = ["a", "b", "c"];
const ITEM_COUNT: usize = 9;
const CAPACITY: NonZeroUsize = NonZeroUsize::new(8).expect("positive capacity");

fn problem(fixture: Fixture, items: usize) -> CandidateSelectionProblem {
    let mut problem = CandidateSelectionProblem::new(format!("{fixture:?}"));
    for item in 0..items {
        let item_id = format!("item-{item:02}");
        problem = problem.with_item(CandidateSelectionItem::new(
            item_id.clone(),
            CHOICES
                .iter()
                .copied()
                .map(CandidateSelectionCandidate::new)
                .collect(),
        ));
        let unary_scores = match fixture {
            Fixture::SeparatedUnary => Some([0, 5, 10]),
            Fixture::TiedUnary => Some([1, 1, 1]),
            Fixture::WeakTupleBound => None,
        };
        if let Some(scores) = unary_scores {
            for (choice, score) in CHOICES.into_iter().zip(scores) {
                problem = problem.with_cost(CandidateCost::new(
                    CandidateRef::new(item_id.clone(), choice),
                    "rank-bound-study:unary",
                    1,
                    score,
                    "rank study unary contribution",
                ));
            }
        }
    }
    if matches!(fixture, Fixture::WeakTupleBound) {
        // Every assignment earns one tuple cost, but none of these terms is
        // forced until the last item is fixed. The bound cannot prune here.
        for left in CHOICES {
            for right in CHOICES {
                problem = problem.with_tuple_cost(
                    CandidateTupleCost::builder()
                        .candidates([
                            CandidateRef::new(format!("item-{:02}", items - 2), left),
                            CandidateRef::new(format!("item-{:02}", items - 1), right),
                        ])
                        .feature("rank-bound-study:late-tuple")
                        .weight(1)
                        .value(10)
                        .description("late tuple contribution")
                        .sources([CandidateCostSource::new("synthetic-rank-study")])
                        .build(),
                );
            }
        }
    }
    problem
}

fn measure(
    problem: &CandidateSelectionProblem,
    capacity: NonZeroUsize,
    strategy: RankBoundStrategy,
) -> (RankBoundStudyReport, u128) {
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid benchmark problem"))
        .budget(CpSolveBudget::Unbounded)
        .pool(CandidateSelectionPoolRequest::new(
            capacity,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let start = Instant::now();
    let report = solve(request, strategy).expect("supported benchmark arm");
    (report, start.elapsed().as_nanos())
}

fn paired_samples() {
    let samples = 9_usize;
    for fixture in [
        Fixture::SeparatedUnary,
        Fixture::TiedUnary,
        Fixture::WeakTupleBound,
    ] {
        let problem = problem(fixture, ITEM_COUNT);
        let exhaustive = RankBoundStrategy::Exhaustive;
        let bound = RankBoundStrategy::BranchAndBound;
        let baseline = measure(&problem, CAPACITY, exhaustive).0;
        let experiment = measure(&problem, CAPACITY, bound).0;
        assert_eq!(
            baseline.solutions, experiment.solutions,
            "both arms must prove the same ranked pool for {fixture:?}"
        );
        let mut baseline_samples = Vec::with_capacity(samples);
        let mut experiment_samples = Vec::with_capacity(samples);
        for sample in 0..samples {
            let order = if sample.is_multiple_of(2) {
                [exhaustive, bound]
            } else {
                [bound, exhaustive]
            };
            for strategy in order {
                let (report, elapsed_ns) = measure(&problem, CAPACITY, strategy);
                match strategy {
                    RankBoundStrategy::Exhaustive => {
                        assert_eq!(
                            report, baseline,
                            "exhaustive work and results drifted on sample {sample} for {fixture:?}"
                        );
                        baseline_samples.push(elapsed_ns);
                    }
                    RankBoundStrategy::BranchAndBound => {
                        assert_eq!(
                            report, experiment,
                            "rank-bound work and results drifted on sample {sample} for {fixture:?}"
                        );
                        experiment_samples.push(elapsed_ns);
                    }
                }
            }
        }
        println!(
            "{}",
            json!({
                "fixture": format!("{fixture:?}"), "items": ITEM_COUNT, "choices_per_item": CHOICES.len(),
                "capacity": CAPACITY, "trial_order": "alternating after one warm pair",
                "exhaustive": { "stop": baseline.stop, "work": baseline.traversal_work,
                    "bound_work": baseline.bound_work, "samples_ns": baseline_samples },
                "branch_and_bound": { "stop": experiment.stop, "work": experiment.traversal_work,
                    "bound_work": experiment.bound_work, "samples_ns": experiment_samples },
            })
        );
    }
}

fn process_sample(fixture: Fixture, strategy: RankBoundStrategy, repetitions: NonZeroUsize) {
    let instance = problem(fixture, ITEM_COUNT);
    let (first, _) = measure(&instance, CAPACITY, strategy);
    for repetition in 1..repetitions.get() {
        let (report, _) = measure(&instance, CAPACITY, strategy);
        assert_eq!(
            report, first,
            "rank study drifted on repetition {repetition}"
        );
    }
    println!(
        "{}",
        json!({
            "fixture": format!("{fixture:?}"), "strategy": strategy,
            "items": ITEM_COUNT, "choices_per_item": CHOICES.len(), "capacity": CAPACITY,
            "repetitions": repetitions, "peak_rss_kib_before_output": peak_rss_kib(),
            "report": first,
        })
    );
}

#[cfg(target_os = "linux")]
fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?
        .split_ascii_whitespace()
        .next()?
        .parse()
        .ok()
}

#[cfg(not(target_os = "linux"))]
const fn peak_rss_kib() -> Option<u64> {
    None
}

fn main() -> Result<(), String> {
    let args = std::env::args_os()
        .skip(1)
        .map(|argument| {
            argument
                .into_string()
                .map_err(|_invalid| "rank benchmark arguments must be valid UTF-8")
        })
        .collect::<Result<Vec<_>, _>>()?;
    match args.as_slice() {
        [] => paired_samples(),
        [mode, fixture, strategy, count] if mode == "process" => {
            let strategy_choice = match strategy.as_str() {
                "exhaustive" => RankBoundStrategy::Exhaustive,
                "branch-and-bound" => RankBoundStrategy::BranchAndBound,
                _ => return Err(format!("unknown rank strategy {strategy:?}")),
            };
            let repetitions = count
                .parse::<NonZeroUsize>()
                .map_err(|cause| format!("invalid repetition count {count:?}: {cause}"))?;
            process_sample(Fixture::parse(fixture)?, strategy_choice, repetitions);
        }
        _ => {
            return Err(
                "expected no arguments or process <fixture> <strategy> <repetitions>".into(),
            );
        }
    }
    Ok(())
}
