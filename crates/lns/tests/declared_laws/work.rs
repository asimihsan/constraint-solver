// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_lns::{
    CountedWork, CspProblem, DeclaredEvaluationAllowance, DeclaredValidationAllowance,
    DeclaredWorkSpec, PhaseWorkBudget, PhaseWorkBudgetComponents, Problem as _,
};

#[expect(
    clippy::redundant_pub_crate,
    reason = "the sibling law root consumes this focused budget-fixture module"
)]
pub(super) fn phase_work_budget(
    problem: &CspProblem<u8>,
    iterations: u64,
) -> PhaseWorkBudget<DeclaredWorkSpec> {
    let variables = u64::try_from(problem.inventory().domains.len()).unwrap_or(u64::MAX);
    let constraints =
        u64::try_from(problem.inventory().constraint_scopes.len()).unwrap_or(u64::MAX);
    let largest_domain = problem
        .inventory()
        .domains
        .iter()
        .map(Vec::len)
        .max()
        .and_then(|size| u64::try_from(size).ok())
        .unwrap_or(1);
    PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(
            iterations
                .saturating_mul(variables)
                .saturating_mul(largest_domain.max(1)),
        ),
        realization: CountedWork(
            iterations
                .saturating_mul(variables)
                .saturating_mul(largest_domain.max(1)),
        ),
        repair_construction: CountedWork(
            iterations
                .saturating_mul(variables)
                .saturating_mul(largest_domain.max(1)),
        ),
        backend: CountedWork(
            iterations
                .saturating_mul(variables)
                .saturating_mul(largest_domain.max(1)),
        ),
        materialization: CountedWork(
            iterations
                .saturating_mul(variables)
                .saturating_mul(largest_domain.max(1)),
        ),
        evaluation: DeclaredEvaluationAllowance {
            evaluations: iterations,
            constraint_tests: iterations.saturating_mul(constraints),
            soft_objective_evaluations: iterations,
        },
        validation: DeclaredValidationAllowance {
            validations: iterations,
            decisions: iterations.saturating_mul(variables),
            constraint_tests: iterations.saturating_mul(constraints),
            soft_objective_evaluations: iterations,
            evaluation_comparisons: iterations,
        },
    })
}
