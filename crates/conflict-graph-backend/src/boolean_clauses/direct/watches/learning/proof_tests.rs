// SPDX-License-Identifier: MPL-2.0

use proptest::prelude::*;

use super::{
    BooleanFormula, BooleanVerdict, LearningAnswer, LearningLimits, LearningMode, LearningStop,
    Literal, NonZeroU64,
};
use crate::boolean_clauses::{ClauseLimits, ProofError, ProofLimits, ProofRecordingLimits};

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

const PROOF_STORAGE: ProofRecordingLimits = ProofRecordingLimits {
    clauses: 33,
    literal_occurrences: 128,
    clause_width: 4,
};
const PROOF_CHECK: ProofLimits = ProofLimits {
    work: 100_000,
    clauses: 33,
    literal_occurrences: 128,
    clause_width: 4,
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
        .solve_learning_inner(limits, LearningMode::Scan, &mut |clause| {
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
        let recorded = formula.solve_learning_with_proof(LEARNING, LearningMode::Scan, PROOF_STORAGE).unwrap();
        prop_assert_eq!(&recorded.answer.verdict, &answer.verdict);
        prop_assert_eq!(&recorded.answer.work, &answer.work);
        if let Some(proof) = recorded.proof.unwrap() {
            prop_assert_eq!(&proof[..proof.len() - 1], &trace[..]);
            prop_assert_eq!(&answer.verdict, &BooleanVerdict::Unsat);
            prop_assert!(formula.check_rup(&proof, PROOF_CHECK).is_ok());
        } else {
            prop_assert!(matches!(answer.verdict, BooleanVerdict::Sat(_)));
        }

        let mut indexed_trace = Vec::<Vec<i32>>::new();
        let indexed = formula.solve_learning_inner(LEARNING, LearningMode::Indexed, &mut |clause| {
            indexed_trace.push(clause.iter().map(signed).collect());
        }).unwrap();
        prop_assert_eq!(&indexed.verdict, &answer.verdict);
        prop_assert_eq!(indexed.cutoff, answer.cutoff);
        prop_assert_eq!(indexed.work.decisions, answer.work.decisions);
        prop_assert_eq!(indexed.work.propagations, answer.work.propagations);
        prop_assert_eq!(indexed.work.conflicts, answer.work.conflicts);
        prop_assert_eq!(indexed.work.trail_high_water, answer.work.trail_high_water);
        prop_assert_eq!(indexed.nonchronological_jumps, answer.nonchronological_jumps);
        prop_assert_eq!(indexed_trace, trace);

        for mode in [LearningMode::MinimizedScan, LearningMode::MinimizedIndexed] {
            let mut minimized_trace = Vec::<Vec<i32>>::new();
            let minimized = formula.solve_learning_inner(LEARNING, mode, &mut |clause| {
                minimized_trace.push(clause.iter().map(signed).collect());
            }).unwrap();
            prop_assert!(matches!(
                (&minimized.verdict, &answer.verdict),
                (BooleanVerdict::Unsat, BooleanVerdict::Unsat)
                    | (BooleanVerdict::Sat(_), BooleanVerdict::Sat(_))
            ));
            prop_assert!(check_proof(
                4, &clauses, &minimized_trace, minimized.verdict == BooleanVerdict::Unsat,
            ));
        }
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

#[test]
fn heap_maintenance_respects_its_own_cutoff_boundary() {
    let formula = BooleanFormula::new(2, &CONFLICTS.map(Vec::from), INPUT).unwrap();
    for (budget, expected, installed) in [
        (48, BooleanVerdict::Unknown, 0),
        (49, BooleanVerdict::Unknown, 1),
        (50, BooleanVerdict::Unknown, 1),
        (54, BooleanVerdict::Unknown, 1),
        (55, BooleanVerdict::Unsat, 1),
        (56, BooleanVerdict::Unsat, 1),
    ] {
        let result = formula
            .solve_learning_indexed(LearningLimits {
                work: NonZeroU64::new(budget).unwrap(),
                ..LEARNING
            })
            .unwrap();
        assert_eq!(result.verdict, expected);
        assert_eq!(result.learned_clauses, installed);
        assert_eq!(result.work.work, budget.min(55));
    }

    let sat = BooleanFormula::new(2, &[vec![1, 2]], INPUT).unwrap();
    let result = sat.solve_learning_indexed(LEARNING).unwrap();
    assert_eq!(result.verdict, BooleanVerdict::Sat(vec![true, true]));
    assert_eq!(result.work.work, 19);
}

#[test]
fn minimizing_a_reachable_clause_changes_its_second_watch() {
    let input = [
        vec![-2, 1],
        vec![2, 3],
        vec![-1, -2, -3, 4],
        vec![-1, -2, -3, -4],
    ];
    let formula = BooleanFormula::new(4, &input, INPUT).unwrap();
    let (ordinary, original) = checked_trace(&formula, LEARNING);
    assert_eq!(original, [vec![-3, -1, -2]]);
    assert!(matches!(ordinary.verdict, BooleanVerdict::Sat(_)));

    for (work, expected_count) in [(87, 0), (91, 0), (92, 1), (103, 1)] {
        let mut clauses = Vec::<Vec<i32>>::new();
        let answer = formula
            .solve_learning_inner(
                LearningLimits {
                    work: NonZeroU64::new(work).unwrap(),
                    ..LEARNING
                },
                LearningMode::MinimizedScan,
                &mut |clause| clauses.push(clause.iter().map(signed).collect()),
            )
            .unwrap();
        assert_eq!(clauses.len(), expected_count);
        assert_eq!(answer.raw_learned_literals, 3 * expected_count as u64);
        assert_eq!(answer.learned_literals, 2 * expected_count);
        assert_eq!(answer.widest_raw_clause, 3 * expected_count);
        assert_eq!(answer.widest_retained_clause, 2 * expected_count);
        if expected_count != 0 {
            assert_eq!(clauses, [vec![-3, -2]]);
        }
        if work < 103 {
            assert_eq!(answer.verdict, BooleanVerdict::Unknown);
            assert_eq!(answer.cutoff, Some(LearningStop::Work));
        } else {
            assert!(matches!(answer.verdict, BooleanVerdict::Sat(_)));
        }
        assert!(check_proof(4, &input, &clauses, false));
    }

    for limits in [
        LearningLimits {
            learned_clause_width: 2,
            ..LEARNING
        },
        LearningLimits {
            learned_literals: 2,
            ..LEARNING
        },
    ] {
        let answer = formula
            .solve_learning_with_mode(limits, LearningMode::MinimizedScan)
            .unwrap();
        assert_eq!(answer.verdict, BooleanVerdict::Unknown);
        assert_eq!(answer.cutoff, Some(LearningStop::LearnedStorage));
        assert_eq!(answer.learned_clauses, 0);
    }
}

#[test]
fn recording_caps_do_not_change_the_solver_verdict_or_hide_cutoffs() {
    let formula = BooleanFormula::new(2, &CONFLICTS.map(Vec::from), INPUT).unwrap();
    for limits in [
        ProofRecordingLimits {
            clauses: 1,
            ..PROOF_STORAGE
        },
        ProofRecordingLimits {
            clause_width: 0,
            ..PROOF_STORAGE
        },
        ProofRecordingLimits {
            literal_occurrences: 0,
            ..PROOF_STORAGE
        },
    ] {
        let recorded = formula
            .solve_learning_with_proof(LEARNING, LearningMode::Scan, limits)
            .unwrap();
        assert_eq!(recorded.answer.verdict, BooleanVerdict::Unsat);
        assert!(matches!(recorded.proof, Err(ProofError::Limit(_))));
    }
    let recorded = formula
        .solve_learning_with_proof(
            LearningLimits {
                work: NonZeroU64::MIN,
                ..LEARNING
            },
            LearningMode::Scan,
            PROOF_STORAGE,
        )
        .unwrap();
    assert_eq!(recorded.answer.verdict, BooleanVerdict::Unknown);
    assert!(recorded.proof.unwrap().is_none());

    let root = BooleanFormula::new(0, &[vec![]], INPUT).unwrap();
    let recorded = root
        .solve_learning_with_proof(LEARNING, LearningMode::Scan, PROOF_STORAGE)
        .unwrap();
    let proof = recorded.proof.unwrap().unwrap();
    assert_eq!(proof, [Vec::<i32>::new()]);
    assert!(root.check_rup(&proof, PROOF_CHECK).is_ok());
}
