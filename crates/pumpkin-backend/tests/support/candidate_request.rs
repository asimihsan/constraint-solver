// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared consuming-request boundary for Pumpkin candidate test fixtures.

#![allow(
    clippy::expect_used,
    clippy::redundant_pub_crate,
    dead_code,
    reason = "each integration test includes this shared fixture module and uses a different view; static fixtures fail loudly"
)]

use std::num::NonZeroUsize;

use constraint_solver_core::{
    CandidateSelectionBackend, CandidateSelectionOutcome, CandidateSelectionPoolPolicy,
    CandidateSelectionPoolReport, CandidateSelectionPoolRequest, CandidateSelectionProblem,
    CandidateSelectionReport, CandidateSelectionSolveRequest, CpSolveBudget,
    ValidatedCandidateModel,
};

pub(super) fn request(
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested_solutions: NonZeroUsize,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid candidate fixture"))
        .budget(budget)
        .pool(CandidateSelectionPoolRequest::new(
            requested_solutions,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
}

pub(super) fn outcome(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested_solutions: NonZeroUsize,
) -> CandidateSelectionOutcome {
    backend.solve_request(request(problem, budget, requested_solutions))
}

pub(super) fn report(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
) -> CandidateSelectionReport {
    outcome(backend, problem, budget, NonZeroUsize::MIN).into_report()
}

pub(super) fn pool_report(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested_solutions: NonZeroUsize,
) -> CandidateSelectionPoolReport {
    outcome(backend, problem, budget, requested_solutions).into_pool_report()
}
