// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "the measurement requires valid models and non-zero request sizes"
)]
#![expect(
    clippy::print_stdout,
    reason = "the increment's deliverable is a printed measurement table"
)]
#![cfg(not(target_arch = "wasm32"))]

//! The increment's measurement: what conflict analysis derives, at which
//! arity, how much of it the engine can act on, and what that does to search
//! work.
//!
//! Run it with `cargo test -p constraint-solver-conflict-graph-backend --test
//! nogood_measurement -- --nocapture`. It asserts only self-consistency; the
//! measured counters are printed so they can be compared across runs.
//!
//! Two coverage facts, stated rather than papered over. The eight
//! `CandidateProfileCase` benchmark rows live in `crates/cli`, which depends on
//! this crate and cannot be depended on from here, so they are **not**
//! measured. And `n-queens-4` terminates in a handful of trials, so a delta
//! measured on it would be noise; the search-heavy families exist for that
//! reason.

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy, LearnedNogoodPolicy,
    LearnedNogoodStatistics, NogoodSizeBound,
};
use constraint_solver_model::{
    BackendEvidence, CandidateSelectionPoolReport, CandidateSelectionProblem,
    CandidateSelectionSearchWork, CandidateSelectionSolveRequest, CpSolveBudget,
    ValidatedCandidateModel,
};

#[path = "support/families.rs"]
mod families;

use families::Family;

const LEARNING: LearnedNogoodPolicy = LearnedNogoodPolicy::DecisionCut {
    bound: NogoodSizeBound::UnitAndBinary,
};
const BASELINE: LearnedNogoodPolicy = LearnedNogoodPolicy::Disabled;

fn solve(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    learning: LearnedNogoodPolicy,
) -> (CandidateSelectionPoolReport, LearnedNogoodStatistics) {
    let backend = ConflictGraphCandidateSelectionBackend::with_inference(
        InferencePolicy::MaintainingArcConsistency,
    )
    .with_learned_nogoods(learning);
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid model"))
        .budget(CpSolveBudget::Unbounded)
        .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
            requested,
            constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    let (outcome, statistics) = backend.solve_request_instrumented(request).into_parts();
    (outcome.into_pool_report(), statistics)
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

fn histogram(counts: &[u64]) -> String {
    counts
        .iter()
        .enumerate()
        .filter(|(_, count)| **count > 0)
        .map(|(arity, count)| format!("{arity}:{count}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn measure(label: &str, family: &Family, requested: NonZeroUsize) {
    let (learned_report, statistics) = solve(&family.problem, requested, LEARNING);
    let (baseline_report, _) = solve(&family.problem, requested, BASELINE);
    let learned = work(&learned_report);
    let baseline = work(&baseline_report);
    let counters = statistics.work();
    println!(
        "{label} {} K={requested}\n  \
         conflicts={} derived={} incomplete={} arity[{}] prefix-shaped={} gapped={}\n  \
         retained unit={} binary={} discarded over-bound={} duplicate={} vacuous={} prunes={}\n  \
         work on/off: decisions {}/{} trials {}/{} prunes {}/{} support {}/{} arcs {}/{} \
         backtracks {}/{} assignments {}/{}",
        family.name(),
        counters.conflicts_analyzed,
        counters.nogoods_derived,
        counters.incomplete_analyses,
        histogram(statistics.arity_histogram()),
        counters.prefix_shaped_cuts,
        counters.gapped_cuts,
        counters.retained_unit,
        counters.retained_binary,
        counters.discarded_over_bound,
        counters.discarded_duplicate,
        counters.discarded_vacuous,
        counters.branch_prunes,
        learned.decisions,
        baseline.decisions,
        learned.candidate_trials,
        baseline.candidate_trials,
        learned.empty_domain_prunes,
        baseline.empty_domain_prunes,
        learned.support_words_examined,
        baseline.support_words_examined,
        learned.arc_revisions,
        baseline.arc_revisions,
        learned.backtracks,
        baseline.backtracks,
        learned.completed_assignments,
        baseline.completed_assignments,
    );
    assert_eq!(
        learned_report.solutions(),
        baseline_report.solutions(),
        "{}: the measurement must compare runs that agree on results",
        family.name()
    );
}

#[test]
fn decision_cut_measurement_over_the_standard_families() {
    println!("== exhaustive, oracle-reachable families ==");
    for family in families::oracle_reachable() {
        let requested = family.exhaustive_request;
        measure("exhaustive", &family, requested);
    }
    println!("== exhaustive, search-heavy families ==");
    for family in families::search_heavy() {
        let requested = family.exhaustive_request;
        measure("exhaustive", &family, requested);
    }
    println!("== exhaustive, leading independent variable ==");
    for family in families::leading_independent() {
        let requested = family.exhaustive_request;
        measure("exhaustive", &family, requested);
    }
    println!("== first-solution ==");
    for family in families::oracle_reachable()
        .into_iter()
        .chain(families::search_heavy())
        .chain(families::leading_independent())
    {
        measure("first", &family, NonZeroUsize::MIN);
    }
}
