// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Structural declaration laws kept separate from search trajectory laws.

use super::*;

#[test]
#[should_panic(expected = "at least one assignable value")]
fn declaring_a_variable_over_an_empty_domain_panics() {
    let mut problem: CspProblem<u8> = CspProblem::new();
    drop(problem.variables(1, Vec::new()));
}

#[test]
#[should_panic(expected = "distinct values")]
fn declaring_a_duplicated_domain_value_panics() {
    let mut problem = CspProblem::new();
    drop(problem.variables(1, vec![0_u8, 0]));
}

#[test]
#[should_panic(expected = "non-empty scope")]
fn declaring_an_empty_scope_panics() {
    let mut problem = CspProblem::new();
    drop(problem.variables(2, vec![0_u8, 1]));
    problem.constraint(Vec::new(), |_scope| true);
}

#[test]
#[should_panic(expected = "declared variables")]
fn declaring_an_undeclared_scope_variable_panics() {
    let mut problem = CspProblem::new();
    drop(problem.variables(2, vec![0_u8, 1]));
    problem.constraint(vec![VariableId(7)], |_scope| true);
}

#[test]
#[should_panic(expected = "distinct variables")]
fn declaring_a_duplicated_scope_variable_panics() {
    let mut problem = CspProblem::new();
    let ids = problem.variables(2, vec![0_u8, 1]);
    problem.constraint(vec![ids[0], ids[0]], |_scope| true);
}

#[test]
#[should_panic(expected = "every declared variable exactly once")]
fn evaluating_a_partial_assignment_panics() {
    let problem = chain_not_equal(4, 3);
    drop(evaluate(&problem, &vec![0, 0]));
}

#[test]
fn the_empty_instance_is_representable() {
    let mut problem: CspProblem<u8> = CspProblem::new();
    assert_eq!(problem.variables(0, Vec::new()).as_slice(), []);
    assert!(evaluate(&problem, &Vec::new()).conflicts().is_empty());
}

#[test]
fn scope_order_reaches_the_test_verbatim() {
    let mut ordered = CspProblem::new();
    let ids = ordered.variables(2, vec![0_u8, 1]);
    ordered.constraint(
        vec![ids[0], ids[1]],
        |values| matches!(values, [left, right] if left < right),
    );
    let mut reversed = CspProblem::new();
    let swapped = reversed.variables(2, vec![0_u8, 1]);
    reversed.constraint(
        vec![swapped[1], swapped[0]],
        |values| matches!(values, [left, right] if left < right),
    );

    let state = vec![0, 1];
    assert!(evaluate(&ordered, &state).conflicts().is_empty());
    assert_eq!(evaluate(&reversed, &state).score().violations().get(), 1);
}
