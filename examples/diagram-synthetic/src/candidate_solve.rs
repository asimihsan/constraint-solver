// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared one-request candidate solve boundary for proof fixtures.

#![allow(
    clippy::redundant_pub_crate,
    reason = "private sibling modules share this crate-local proof-fixture boundary"
)]

use std::num::NonZeroUsize;

use constraint_solver_core::{
    CandidateSelectionBackend, CandidateSelectionPoolPolicy, CandidateSelectionPoolReport,
    CandidateSelectionPoolRequest, CandidateSelectionProblem, CandidateSelectionReport,
    CandidateSelectionSolveRequest, CpSolveBudget, ValidatedCandidateModel,
};

pub(crate) fn report(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
) -> CandidateSelectionReport {
    outcome(backend, problem, budget, NonZeroUsize::MIN).into_report()
}

pub(crate) fn pool_report(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested_solutions: NonZeroUsize,
) -> CandidateSelectionPoolReport {
    outcome(backend, problem, budget, requested_solutions).into_pool_report()
}

fn outcome(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested_solutions: NonZeroUsize,
) -> constraint_solver_core::CandidateSelectionOutcome {
    let request = CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid proof fixture"))
        .budget(budget)
        .pool(CandidateSelectionPoolRequest::new(
            requested_solutions,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build();
    backend.solve_request(request)
}
