// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent shadow counters or ordinary MAC timing for one replay.

use std::{
    error::Error,
    io,
    num::{NonZeroU64, NonZeroUsize},
    time::Instant,
};

use constraint_solver_conflict_graph_backend::{
    ConfiguredConflictGraphCandidateSelectionBackend, mac_support_study,
};
use constraint_solver_model::{
    CandidateSelectionBackend as _, CandidateSelectionOutcome, CandidateSelectionPoolPolicy,
    CandidateSelectionPoolRequest, CandidateSelectionProblem, CandidateSelectionSolveRequest,
    CpSolveBudget, ValidatedCandidateModel,
};
use serde::{Deserialize, Serialize};

#[path = "../tests/support/mac_support_fixture.rs"]
mod fixture;

#[derive(Deserialize)]
#[serde(untagged)]
enum Model {
    Envelope { problem: CandidateSelectionProblem },
    Raw(CandidateSelectionProblem),
}

fn input(name: &str) -> Result<CandidateSelectionProblem, Box<dyn Error>> {
    if name == "wide" {
        return Ok(fixture::wide_model());
    }
    let (Model::Envelope { problem } | Model::Raw(problem)) =
        serde_json::from_slice(&std::fs::read(name)?)?;
    Ok(problem)
}

fn budget(raw: &str) -> Result<CpSolveBudget, Box<dyn Error>> {
    if raw == "unbounded" {
        Ok(CpSolveBudget::Unbounded)
    } else {
        Ok(CpSolveBudget::search_cycle_limit(
            raw.parse::<NonZeroU64>()?,
        ))
    }
}

fn output<T: Serialize>(
    outcome: CandidateSelectionOutcome,
    measurement: &T,
) -> Result<(), Box<dyn Error>> {
    #[derive(Serialize)]
    struct Row<'measurement, T> {
        report: constraint_solver_model::DeterministicCandidateSelectionPoolReport,
        measurement: &'measurement T,
    }

    serde_json::to_writer(
        io::stdout().lock(),
        &Row {
            report: outcome.into_pool_report().deterministic_projection(),
            measurement,
        },
    )?;
    Ok(())
}

#[derive(Serialize)]
struct Timing {
    iterations: NonZeroU64,
    backend_elapsed_ns: u128,
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [mode, model, capacity_arg, limit, iterations_arg] = args.as_slice() else {
        return Err("usage: mac_support_probe <shadow|ordinary> <wide|model.json> <capacity> <unbounded|cycles> <iterations>".into());
    };
    let problem = input(model)?;
    let budget = budget(limit)?;
    let capacity = capacity_arg.parse::<NonZeroUsize>()?;
    let iterations = iterations_arg.parse::<NonZeroU64>()?;
    let request = || {
        Ok::<_, Box<dyn Error>>(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(&problem)?)
                .pool(CandidateSelectionPoolRequest::new(
                    capacity,
                    CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                ))
                .budget(budget)
                .build(),
        )
    };
    match mode.as_str() {
        "shadow" if iterations == NonZeroU64::MIN => {
            let (outcome, work) = mac_support_study::solve(request()?);
            output(outcome, &work)
        }
        "ordinary" => {
            let backend =
                ConfiguredConflictGraphCandidateSelectionBackend::maintaining_arc_consistency();
            let mut nanos = 0;
            let mut last = None;
            for _ in 0..iterations.get() {
                let admitted = request()?;
                let started = Instant::now();
                let outcome = backend.solve_request(admitted);
                nanos += started.elapsed().as_nanos();
                last = Some(outcome);
            }
            let outcome = last.ok_or("ordinary study did not run")?;
            output(
                outcome,
                &Timing {
                    iterations,
                    backend_elapsed_ns: nanos,
                },
            )
        }
        _ => Err("unknown mode or shadow requested with more than one iteration".into()),
    }
}
