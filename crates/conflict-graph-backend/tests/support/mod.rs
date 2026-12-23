// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(
    clippy::definition_in_module_root,
    reason = "shared integration-test fixture roots expose one reusable helper API"
)]
#![expect(
    clippy::expect_used,
    reason = "test request helpers require valid fixture construction"
)]
#![expect(
    clippy::redundant_pub_crate,
    reason = "helpers are shared with the private integration-test parent module"
)]

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateSelectionBackend, CandidateSelectionPoolPolicy, CandidateSelectionPoolReport,
    CandidateSelectionPoolRequest, CandidateSelectionProblem, CandidateSelectionReport,
    CandidateSelectionSolveRequest, CpSolveBudget, ValidatedCandidateModel,
};

pub(super) fn request(
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested: NonZeroUsize,
) -> CandidateSelectionSolveRequest {
    CandidateSelectionSolveRequest::builder()
        .model(ValidatedCandidateModel::new(problem).expect("valid test model"))
        .budget(budget)
        .pool(CandidateSelectionPoolRequest::new(
            requested,
            CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        ))
        .build()
}

pub(super) fn solve(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
) -> CandidateSelectionReport {
    backend
        .solve_request(request(problem, budget, NonZeroUsize::MIN))
        .into_report()
}

pub(super) fn solve_pool(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested: NonZeroUsize,
) -> CandidateSelectionPoolReport {
    solve_pool_with_policy(
        backend,
        problem,
        budget,
        requested,
        CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
    )
}

pub(super) fn solve_pool_with_policy(
    backend: &impl CandidateSelectionBackend,
    problem: &CandidateSelectionProblem,
    budget: CpSolveBudget,
    requested: NonZeroUsize,
    policy: CandidateSelectionPoolPolicy,
) -> CandidateSelectionPoolReport {
    backend
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid test model"))
                .budget(budget)
                .pool(CandidateSelectionPoolRequest::new(requested, policy))
                .build(),
        )
        .into_pool_report()
}
