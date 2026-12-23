// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "laws require valid models and non-zero request sizes"
)]
#![cfg(not(target_arch = "wasm32"))]

//! Result parity across the whole measured corpus.
//!
//! Check equal results across the benchmark families so inference policies
//! can be compared on the same search problem.

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
};
use constraint_solver_model::{
    CandidateSelectionBackend as _, CandidateSelectionPoolReport, CandidateSelectionPoolStatus,
    CandidateSelectionProblem, CandidateSelectionSolveRequest, CpSolveBudget,
    ValidatedCandidateModel,
};

#[path = "support/families.rs"]
mod families;

use families::{Family, RandomBinaryCsp, fixed_binary_csp};

fn solve(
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

/// Compares one family under both policies and reports which pool status both
/// reached, so a caller can assert coverage rather than assume it.
fn same_ordered_results(
    name: &str,
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
) -> CandidateSelectionPoolStatus {
    let closure = solve(problem, requested, InferencePolicy::SingletonClosure);
    let arc = solve(
        problem,
        requested,
        InferencePolicy::MaintainingArcConsistency,
    );
    assert_eq!(closure.status(), arc.status(), "{name} status");
    assert_eq!(
        closure.pool_status(),
        arc.pool_status(),
        "{name} pool status"
    );
    assert_eq!(
        closure.solutions(),
        arc.solutions(),
        "{name} ordered solution list"
    );
    closure.pool_status()
}

/// **Every family the measurement tables quote returns the same answer under
/// both policies.**
///
/// The propagation-cost example reports node counts and timings for the pure
/// `!=` families, three n-queens sizes, and the whole fan-out sweep. A number
/// from a family whose *answer* differs between the policies would be
/// comparing two different searches, so the parity has to cover exactly the
/// families that are quoted rather than a sample of them.
///
/// The named families are compared over their exhaustive request; the wide
/// ones at K=1, because K=1 is what the tables measure and therefore what
/// parity is needed for.
///
/// The **coverage of each row is asserted, not described**: a K=1 comparison
/// is a single-candidate comparison, and calling it exhaustive in a comment
/// would be the same defect as calling a truncated pool exhausted. The
/// `assert_eq!` on the returned pool status is what pins which kind each row
/// actually got.
#[test]
fn every_measured_family_returns_the_same_ordered_solutions_under_both_policies() {
    for Family {
        problem,
        exhaustive_request,
    } in families::pure_not_equals()
    {
        let coverage = same_ordered_results(&problem.name, &problem, exhaustive_request);
        assert_eq!(
            coverage,
            CandidateSelectionPoolStatus::Exhausted,
            "{} is quoted at its exhaustive request",
            problem.name
        );
    }

    let single = NonZeroUsize::MIN;
    for size in [8_usize, 10, 12] {
        let problem = families::queens(size);
        let coverage = same_ordered_results(&problem.name, &problem, single);
        assert_eq!(
            coverage,
            CandidateSelectionPoolStatus::SingleCandidate,
            "{} is quoted at K=1",
            problem.name
        );
    }
    for (items, domain, density_percent) in [(12_usize, 8_usize, 50_u64), (15, 8, 60)] {
        for fan_out in 1..=6_usize {
            let problem = fixed_binary_csp(RandomBinaryCsp {
                name: "random-binary-measured",
                items,
                domain,
                density_percent,
                fan_out,
                seed: 238,
            });
            let row = format!("n{items} d{domain} p{density_percent} fan-out {fan_out}");
            let coverage = same_ordered_results(&row, &problem, single);
            assert_eq!(
                coverage,
                CandidateSelectionPoolStatus::SingleCandidate,
                "{row} is quoted at K=1"
            );
        }
    }
}
