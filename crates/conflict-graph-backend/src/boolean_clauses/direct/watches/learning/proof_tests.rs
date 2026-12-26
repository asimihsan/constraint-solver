// SPDX-License-Identifier: MPL-2.0

use proptest::prelude::*;

use super::{
    BooleanFormula, BooleanVerdict, LearningAnswer, LearningLimits, LearningStop, Literal,
    NonZeroU64,
};
use crate::boolean_clauses::ClauseLimits;

const INPUT: ClauseLimits = ClauseLimits {
    variables: 4,
    clauses: 12,
    literal_occurrences: 48,
    clause_width: 4,
};
const LEARNING: LearningLimits = LearningLimits {
    work: NonZeroU64::new(100_000).unwrap(),
    learned_clauses: 32,
    learned_literals: 128,
    learned_clause_width: 4,
};

fn signed(literal: &Literal) -> i32 {
    let variable = i32::try_from(literal.variable + 1).unwrap();
    if literal.positive {
        variable
    } else {
        -variable
    }
}

// This oracle rescans normalized clauses and does not use the search trail,
// reasons, or watches. A consequence is accepted only if its negation
// leads to a contradiction by unit propagation.
fn is_rup(variables: usize, database: &[Vec<i32>], clause: &[i32]) -> bool {
    let mut values = vec![0; variables + 1];
    for &literal in clause {
        let slot = &mut values[literal.unsigned_abs() as usize];
        if *slot == literal {
            return true;
        }
        *slot = -literal;
    }
    loop {
        let mut changed = false;
        for input in database {
            let mut free = input
                .iter()
                .copied()
                .filter(|literal| values[literal.unsigned_abs() as usize] == 0);
            let unit = free.next();
            if free.next().is_some()
                || input
                    .iter()
                    .any(|literal| values[literal.unsigned_abs() as usize] == *literal)
            {
                continue;
            }
            let Some(unit) = unit else {
                return true;
            };
            values[unit.unsigned_abs() as usize] = unit;
            changed = true;
        }
        if !changed {
            return false;
        }
    }
}

fn checked_trace(
    formula: &BooleanFormula,
    limits: LearningLimits,
) -> (LearningAnswer, Vec<Vec<i32>>) {
    let mut trace = Vec::new();
    let answer = formula
        .solve_learning_inner(limits, &mut |clause| {
            trace.push(clause.iter().map(signed).collect())
        })
        .unwrap();
    (answer, trace)
}

fn check_proof(
    variables: usize,
    input: &[Vec<i32>],
    trace: &[Vec<i32>],
    expect_unsat: bool,
) -> bool {
    let mut database: Vec<Vec<i32>> = input.to_vec();
    for clause in &mut database {
        clause.sort_unstable();
        clause.dedup();
    }
    for clause in trace {
        if !is_rup(variables, &database, clause) {
            return false;
        }
        database.push(clause.clone());
    }
    !expect_unsat || is_rup(variables, &database, &[])
}

const CONFLICTS: [[i32; 2]; 4] = [[1, 2], [1, -2], [-1, 2], [-1, -2]];

#[test]
fn checker_requires_a_valid_ordered_derivation() {
    assert!(!check_proof(2, &[vec![1, 2]], &[vec![1]], false));
    let input = CONFLICTS.map(Vec::from);
    assert!(!check_proof(2, &input, &[], true));
    assert!(!check_proof(2, &input, &[vec![], vec![1]], true));
    assert!(check_proof(2, &input, &[vec![1]], true));

    assert!(check_proof(0, &[vec![]], &[], true));
    assert!(!check_proof(0, &[], &[], true));
    assert!(check_proof(1, &[vec![1, 1], vec![-1]], &[], true));
    assert!(!check_proof(1, &[vec![1, -1]], &[vec![1]], false));
}

#[test]
fn storage_cutoff_before_the_first_clause_leaves_the_proof_incomplete() {
    let input = CONFLICTS.map(Vec::from);
    let formula = BooleanFormula::new(2, &input, INPUT).unwrap();
    let (complete, trace) = checked_trace(&formula, LEARNING);
    assert_eq!(complete.verdict, BooleanVerdict::Unsat);
    assert!(!trace.is_empty());
    assert!(check_proof(2, &input, &trace, true));

    let (cutoff, prefix) = checked_trace(
        &formula,
        LearningLimits {
            learned_clauses: 0,
            ..LEARNING
        },
    );
    assert_eq!(cutoff.verdict, BooleanVerdict::Unknown);
    assert_eq!(cutoff.cutoff, Some(LearningStop::LearnedStorage));
    assert!(prefix.is_empty());
    assert!(!check_proof(2, &input, &prefix, true));
}

#[test]
fn proof_trace_does_not_promote_a_work_cutoff() {
    let input = CONFLICTS.map(Vec::from);
    let formula = BooleanFormula::new(2, &input, INPUT).unwrap();
    let complete = formula.solve_learning(LEARNING).unwrap();
    for (budget, expected) in [
        (complete.work.work - 1, BooleanVerdict::Unknown),
        (complete.work.work, BooleanVerdict::Unsat),
        (complete.work.work + 1, BooleanVerdict::Unsat),
    ] {
        let limits = LearningLimits {
            work: NonZeroU64::new(budget).unwrap(),
            ..LEARNING
        };
        let ordinary = formula.solve_learning(limits).unwrap();
        let (recorded, trace) = checked_trace(&formula, limits);

        assert_eq!(recorded.verdict, expected);
        assert_eq!(recorded.verdict, ordinary.verdict);
        assert_eq!(recorded.work, ordinary.work);
        assert_eq!(recorded.cutoff, ordinary.cutoff);
        assert_eq!(trace.len(), ordinary.learned_clauses);
        assert!(check_proof(2, &input, &trace, true));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn installed_clauses_and_unsat_results_have_independent_proofs(
        clauses in prop::collection::vec(prop::collection::vec(
            (1_i32..=4, any::<bool>()).prop_map(|(v, positive)| if positive { v } else { -v }),
            1..5,
        ), 0..13),
    ) {
        let formula = BooleanFormula::new(4, &clauses, INPUT).unwrap();
        let (answer, trace) = checked_trace(&formula, LEARNING);
        prop_assert_ne!(&answer.verdict, &BooleanVerdict::Unknown);
        prop_assert_eq!(trace.len(), answer.learned_clauses);
        prop_assert_eq!(trace.iter().map(Vec::len).sum::<usize>(), answer.learned_literals);
        prop_assert!(check_proof(4, &clauses, &trace, answer.verdict == BooleanVerdict::Unsat));
    }
}

#[test]
fn phase_counts_partition_every_budget_prefix() {
    let formula = BooleanFormula::new(2, &CONFLICTS.map(Vec::from), INPUT).unwrap();
    let complete = formula.solve_learning(LEARNING).unwrap();
    let total = complete.work.work;
    let phases = complete.phase_work;
    assert_eq!(phases.preparation, 20);
    assert_eq!(phases.selection, 3);
    assert!(phases.analysis > 0 && phases.propagation > 0 && phases.undo > 0);

    let mut previous = [0; 5];
    for budget in 1..=total + 1 {
        let answer = formula
            .solve_learning(LearningLimits {
                work: NonZeroU64::new(budget).unwrap(),
                ..LEARNING
            })
            .unwrap();
        let phases = answer.phase_work;
        let current = [
            phases.preparation,
            phases.selection,
            phases.propagation,
            phases.analysis,
            phases.undo,
        ];
        assert_eq!(current.iter().sum::<u64>(), answer.work.work);
        assert!(
            current
                .iter()
                .zip(previous)
                .all(|(now, before)| *now >= before)
        );
        if budget < total {
            assert_eq!(answer.verdict, BooleanVerdict::Unknown);
        } else {
            assert_eq!(answer.verdict, BooleanVerdict::Unsat);
        }
        previous = current;
    }
}
