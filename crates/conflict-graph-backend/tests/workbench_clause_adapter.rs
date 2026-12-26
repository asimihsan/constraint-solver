// SPDX-License-Identifier: MPL-2.0

//! Differential checks of an exact-one lowering for bounded Boolean clauses.

use constraint_solver_model::{
    CandidateSelectionSearchTermination, CandidateSelectionTerminationDisposition, CpSolveBudget,
    ExhaustedSearchCycleLimit,
};
use proptest::prelude::*;
use std::num::NonZeroU64;

use constraint_solver_conflict_graph_backend::boolean_clauses::{
    BooleanFormula, BooleanVerdict, ClauseError, ClauseLimits,
};

const LIMITS: ClauseLimits = ClauseLimits {
    variables: 4,
    clauses: 6,
    literal_occurrences: 24,
    clause_width: 4,
};

fn satisfies(clauses: &[Vec<i32>], assignment: &[bool]) -> bool {
    clauses.iter().all(|clause| {
        clause
            .iter()
            .any(|&literal| assignment[literal.unsigned_abs() as usize - 1] == (literal > 0))
    })
}

fn solve(variables: usize, clauses: &[Vec<i32>], budget: CpSolveBudget) -> BooleanVerdict {
    BooleanFormula::new(variables, clauses, LIMITS)
        .unwrap()
        .solve(budget)
        .unwrap()
        .verdict
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn exact_one_lowering_agrees_with_labeled_truth_assignments(
        (variables, clauses) in (1_usize..5).prop_flat_map(|variables| {
            let literals = (1..=variables as i32, any::<bool>())
                .prop_map(|(variable, positive)| if positive { variable } else { -variable });
            (Just(variables), prop::collection::vec(prop::collection::vec(literals, 0..5), 0..7))
        }),
    ) {
        let expected = (0..(1_usize << variables)).any(|bits| {
            let assignment: Vec<_> = (0..variables)
                .map(|index| bits & (1_usize << index) != 0)
                .collect();
            satisfies(&clauses, &assignment)
        });
        let actual = solve(variables, &clauses, CpSolveBudget::Unbounded);
        if expected {
            let BooleanVerdict::Sat(assignment) = actual else {
                return Err(TestCaseError::fail(format!("expected SAT, got {actual:?}")));
            };
            prop_assert!(satisfies(&clauses, &assignment));
        } else {
            prop_assert_eq!(actual, BooleanVerdict::Unsat);
        }
    }
}

#[test]
fn complementary_unit_clauses_have_no_choice_assignment() {
    let clauses = vec![vec![1], vec![-1]];
    assert_eq!(
        solve(1, &clauses, CpSolveBudget::Unbounded),
        BooleanVerdict::Unsat,
    );
}

#[test]
fn the_empty_formula_and_empty_clause_have_opposite_results() {
    assert_eq!(
        solve(0, &[], CpSolveBudget::Unbounded),
        BooleanVerdict::Sat(Vec::new()),
    );
    assert_eq!(
        solve(0, &[Vec::new()], CpSolveBudget::Unbounded),
        BooleanVerdict::Unsat,
    );
}

#[test]
fn malformed_literals_and_incomplete_assignments_are_rejected() {
    for literal in [0, 2, -2, i32::MIN] {
        assert_eq!(
            BooleanFormula::new(1, &[vec![literal]], LIMITS).unwrap_err(),
            ClauseError::InvalidLiteral(literal),
        );
    }
    let formula = BooleanFormula::new(1, &[vec![1]], LIMITS).unwrap();
    assert!(!formula.satisfies(&[]));
    assert!(!formula.satisfies(&[true, false]));
    assert!(formula.satisfies(&[true]));
}

#[test]
fn public_formula_enforces_each_preparation_limit() {
    let limits = ClauseLimits {
        variables: 2,
        clauses: 2,
        literal_occurrences: 3,
        clause_width: 2,
    };
    let clauses = [vec![1, 1], vec![-2]];
    let formula = BooleanFormula::new(2, &clauses, limits).unwrap();
    assert_eq!(formula.literal_occurrences(), 3);
    for (smaller, resource) in [
        (
            ClauseLimits {
                variables: 1,
                ..limits
            },
            "variable",
        ),
        (
            ClauseLimits {
                clauses: 1,
                ..limits
            },
            "clause",
        ),
        (
            ClauseLimits {
                literal_occurrences: 2,
                ..limits
            },
            "literal occurrence",
        ),
        (
            ClauseLimits {
                clause_width: 1,
                ..limits
            },
            "clause width",
        ),
    ] {
        assert_eq!(
            BooleanFormula::new(2, &clauses, smaller).unwrap_err(),
            ClauseError::Limit(resource),
        );
    }
    let permissive = ClauseLimits {
        variables: usize::MAX,
        ..limits
    };
    assert_eq!(
        BooleanFormula::new(i32::MAX as usize + 1, &[], permissive).unwrap_err(),
        ClauseError::Limit("variable"),
    );
}

#[test]
fn typed_solve_keeps_cutoff_distinct_from_unsatisfiability() {
    let formula = BooleanFormula::new(
        2,
        &[vec![1, 2], vec![1, -2], vec![-1, 2], vec![-1, -2]],
        LIMITS,
    )
    .unwrap();
    let one = NonZeroU64::MIN;
    let cutoff = formula
        .solve(CpSolveBudget::search_cycle_limit(one))
        .unwrap();
    assert_eq!(cutoff.verdict, BooleanVerdict::Unknown);
    assert_eq!(
        cutoff.termination,
        Some(CandidateSelectionTerminationDisposition::Terminated(
            CandidateSelectionSearchTermination::SearchCycleBudgetExhausted {
                exhausted: ExhaustedSearchCycleLimit::Total(one),
            },
        )),
    );
    assert_eq!(
        formula.solve(CpSolveBudget::Unbounded).unwrap().verdict,
        BooleanVerdict::Unsat
    );
    let empty = BooleanFormula::new(0, &[vec![]], LIMITS)
        .unwrap()
        .solve(CpSolveBudget::Unbounded)
        .unwrap();
    assert_eq!(empty.verdict, BooleanVerdict::Unsat);
    assert_eq!(empty.termination, None);
}
