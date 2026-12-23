// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Preservation checks for the small finite-domain CP backend.

use constraint_solver_model::{
    ConstraintBackend as _, CpConstraint, CpModel, CpSolveBudget, CpSolveStatus, CpVariable,
    SmallFiniteDomainBackend,
};

#[test]
fn preserves_declared_order_and_budget_outcomes() {
    let model = CpModel::new("late first feasible tuple")
        .with_variable(CpVariable::new("x", vec![7, 2]))
        .with_variable(CpVariable::new("y", vec![3, 1]))
        .with_constraint(CpConstraint::EqualsConstant {
            variable: "x".into(),
            value: 2,
        });

    for (limit, status) in [
        (2, CpSolveStatus::Unknown),
        (3, CpSolveStatus::Feasible),
        (4, CpSolveStatus::Optimal),
    ] {
        let report = SmallFiniteDomainBackend.solve(&model, CpSolveBudget::assignment_limit(limit));
        assert_eq!(report.status(), status);
        assert_eq!(report.assignments_visited(), Some(limit));
        assert_eq!(
            report
                .assignment()
                .and_then(|assignment| assignment.get("y")),
            (limit >= 3).then_some(3)
        );
    }

    let unbounded = SmallFiniteDomainBackend.solve(&model, CpSolveBudget::Unbounded);
    assert_eq!(unbounded.status(), CpSolveStatus::Optimal);
    assert_eq!(unbounded.assignments_visited(), Some(4));
    assert_eq!(
        unbounded
            .assignment()
            .and_then(|assignment| assignment.get("y")),
        Some(3)
    );
}
