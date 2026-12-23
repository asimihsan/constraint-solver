// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Contract tests for the optional static variable-relationship capability.

use constraint_solver_lns::{
    CspProblem, EvaluationContext, Problem as _, RelatedVariables as _, VariableId,
};

fn overlapping_problem() -> CspProblem<u8> {
    let mut problem = CspProblem::new();
    let variables = problem.variables(4, vec![0_u8, 1]);
    problem.constraint(vec![variables[0]], |_| true);
    problem.constraint(vec![variables[0], variables[1], variables[2]], |_| true);
    problem.constraint(vec![variables[2], variables[0]], |_| true);
    problem
}

/// Static relationships survive satisfied constraints, retain one occurrence
/// per shared constraint, carry full arity, and append in declared order
/// without clearing the caller's prefix.
#[test]
fn satisfied_constraints_preserve_order_multiplicity_arity_and_prefix() {
    let problem = overlapping_problem();
    let (evaluation, _) = problem.evaluate_with_work(&vec![0_u8; 4], EvaluationContext::RunSetup);
    assert!(
        evaluation.conflicts().is_empty(),
        "the fixture is satisfied, so conflict-derived relationships would be empty"
    );

    let mut related = vec![(VariableId(3), 99)];
    problem.related(VariableId(0), &mut related);
    assert_eq!(
        related,
        vec![
            (VariableId(3), 99),
            (VariableId(1), 3),
            (VariableId(2), 3),
            (VariableId(2), 2),
        ]
    );
}

/// Unary constraints, isolated variables, and ids outside the declared
/// vocabulary contribute no relationships and never disturb prior caller
/// output.
#[test]
fn variables_without_other_declared_scope_members_append_nothing() {
    let problem = overlapping_problem();
    for variable in [VariableId(3), VariableId(u32::MAX)] {
        let mut related = vec![(VariableId(1), 7)];
        problem.related(variable, &mut related);
        assert_eq!(related, vec![(VariableId(1), 7)]);
    }
}

/// Declaring a soft objective changes only evaluation quality; it cannot
/// discard or reorder the structural relationships already declared.
#[test]
fn soft_objective_conversion_retains_the_relationship_stream() {
    let plain = overlapping_problem();
    let mut expected = Vec::new();
    plain.related(VariableId(0), &mut expected);

    let quality = plain.soft_objective(|state: &[u8]| state.iter().copied().sum::<u8>());
    let mut actual = Vec::new();
    quality.related(VariableId(0), &mut actual);
    assert_eq!(actual, expected);
}
