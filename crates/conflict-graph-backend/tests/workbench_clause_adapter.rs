// SPDX-License-Identifier: MPL-2.0

//! Differential checks of an exact-one lowering for bounded Boolean clauses.

use constraint_solver_model::{
    CandidateSelectionSearchTermination, CandidateSelectionTerminationDisposition, CpSolveBudget,
    ExhaustedSearchCycleLimit,
};
use proptest::prelude::*;
use std::num::NonZeroU64;

use constraint_solver_conflict_graph_backend::boolean_clauses::{
    BooleanFormula, BooleanVerdict, ClauseError, ClauseLimits, LearningLimits, LearningStop,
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
    fn owned_backends_agree_with_labeled_truth_assignments(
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
        let exact_one = solve(variables, &clauses, CpSolveBudget::Unbounded);
        let formula = BooleanFormula::new(variables, &clauses, LIMITS).unwrap();
        let direct = formula.solve_direct(NonZeroU64::new(100_000).unwrap());
        let watched = formula.solve_watched(NonZeroU64::new(100_000).unwrap());
        let learned = formula.solve_learning(LEARNING).unwrap();
        for actual in [exact_one, direct.verdict, watched.verdict, learned.verdict] {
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

#[test]
fn direct_solver_unwinds_a_failed_branch_and_respects_every_work_prefix() {
    let formula = BooleanFormula::new(2, &[vec![1, 2], vec![-1, 2], vec![-1, -2]], LIMITS).unwrap();
    let complete = formula.solve_direct(NonZeroU64::new(100).unwrap());
    assert_eq!(complete.verdict, BooleanVerdict::Sat(vec![false, true]));
    assert_eq!(complete.work.conflicts, 1);
    assert_eq!(complete.work.decisions, 2);
    assert_eq!(complete.work.trail_high_water, 2);
    let exact = formula.solve_direct(NonZeroU64::new(complete.work.work).unwrap());
    assert_eq!(exact.verdict, complete.verdict);
    assert_eq!(exact.work, complete.work);
    for limit in 1..complete.work.work {
        let cutoff = formula.solve_direct(NonZeroU64::new(limit).unwrap());
        assert_eq!(cutoff.verdict, BooleanVerdict::Unknown);
        assert_eq!(cutoff.work.work, limit);
    }
}

#[test]
fn direct_solver_unwinds_nested_branches_and_certifies_frontier_exhaustion() {
    let nested = BooleanFormula::new(
        4,
        &[
            vec![1, 4],
            vec![-1, 2, 3],
            vec![-1, 2, -3],
            vec![-1, -2, 3],
            vec![-1, -2, -3],
        ],
        LIMITS,
    )
    .unwrap()
    .solve_direct(NonZeroU64::new(1_000).unwrap());
    assert_eq!(
        nested.verdict,
        BooleanVerdict::Sat(vec![false, false, false, true])
    );
    assert_eq!(nested.work.decisions, 4);
    assert_eq!(nested.work.conflicts, 2);
    assert_eq!(nested.work.trail_high_water, 3);

    let contradiction = BooleanFormula::new(
        2,
        &[vec![1, 2], vec![1, -2], vec![-1, 2], vec![-1, -2]],
        LIMITS,
    )
    .unwrap();
    let complete = contradiction.solve_direct(NonZeroU64::new(1_000).unwrap());
    assert_eq!(complete.verdict, BooleanVerdict::Unsat);
    let exact = contradiction.solve_direct(NonZeroU64::new(complete.work.work).unwrap());
    assert_eq!(exact.verdict, BooleanVerdict::Unsat);
    assert_eq!(exact.work, complete.work);
    for limit in 1..complete.work.work {
        let partial = contradiction.solve_direct(NonZeroU64::new(limit).unwrap());
        assert_eq!(partial.verdict, BooleanVerdict::Unknown);
        assert_eq!(partial.work.work, limit);
    }
}

#[test]
fn watched_propagation_keeps_valid_watches_after_backtracking() {
    let formula = BooleanFormula::new(
        4,
        &[
            vec![1, 4],
            vec![-1, 2, 3],
            vec![-1, 2, -3],
            vec![-1, -2, 3],
            vec![-1, -2, -3],
        ],
        LIMITS,
    )
    .unwrap();
    let full = formula.solve_watched(NonZeroU64::new(111).unwrap());
    assert_eq!(full.work.work, 111);
    let BooleanVerdict::Sat(assignment) = &full.verdict else {
        panic!("expected a complemented branch witness");
    };
    assert!(formula.satisfies(assignment));
    assert_eq!(full.work.conflicts, 2);
    for limit in 1..full.work.work {
        let partial = formula.solve_watched(NonZeroU64::new(limit).unwrap());
        assert_eq!(partial.verdict, BooleanVerdict::Unknown);
        assert_eq!(partial.work.work, limit);
    }
}

#[test]
fn watched_units_propagate_at_root_without_a_full_clause_scan() {
    let formula = BooleanFormula::new(
        4,
        &[vec![1, -1], vec![2, 2], vec![-2, 3], vec![-3, 4], vec![-4]],
        LIMITS,
    )
    .unwrap();
    let complete = formula.solve_watched(NonZeroU64::new(20).unwrap());
    assert_eq!(complete.verdict, BooleanVerdict::Unsat);
    assert_eq!(complete.work.work, 20);
    assert_eq!(complete.work.decisions, 0);
    assert_eq!(complete.work.propagations, 3);
    assert_eq!(complete.work.conflicts, 1);
    let short = formula.solve_watched(NonZeroU64::new(19).unwrap());
    assert_eq!(short.verdict, BooleanVerdict::Unknown);
}

const LEARNING: LearningLimits = LearningLimits {
    work: NonZeroU64::new(100_000).unwrap(),
    learned_clauses: 128,
    learned_literals: 512,
    learned_clause_width: 4,
};

#[test]
fn learning_backjumps_past_an_irrelevant_decision() {
    let formula = BooleanFormula::new(
        4,
        &[vec![-1, -3, 4], vec![-1, -3, -4], vec![1, 2], vec![1, -2]],
        LIMITS,
    )
    .unwrap();
    let answer = formula.solve_learning(LEARNING).unwrap();
    let BooleanVerdict::Sat(witness) = &answer.verdict else {
        panic!("expected a witness after learning");
    };
    assert!(formula.satisfies(witness));
    assert_eq!(answer.learned_clauses, 1);
    assert_eq!(answer.learned_literals, 2);
    assert_eq!(answer.nonchronological_jumps, 1);
}

#[test]
fn an_unstored_learned_clause_stops_without_a_definitive_verdict() {
    let formula = BooleanFormula::new(
        2,
        &[vec![1, 2], vec![1, -2], vec![-1, 2], vec![-1, -2]],
        LIMITS,
    )
    .unwrap();
    let full = formula.solve_learning(LEARNING).unwrap();
    assert_eq!(full.verdict, BooleanVerdict::Unsat);
    assert!(full.learned_clauses > 0);
    let exact = formula
        .solve_learning(LearningLimits {
            work: NonZeroU64::new(full.work.work).unwrap(),
            ..LEARNING
        })
        .unwrap();
    assert_eq!(exact.verdict, BooleanVerdict::Unsat);
    let short = formula
        .solve_learning(LearningLimits {
            work: NonZeroU64::new(full.work.work - 1).unwrap(),
            ..LEARNING
        })
        .unwrap();
    assert_eq!(short.cutoff, Some(LearningStop::Work));
    for limits in [
        LearningLimits {
            learned_clauses: 0,
            ..LEARNING
        },
        LearningLimits {
            learned_literals: 0,
            ..LEARNING
        },
        LearningLimits {
            learned_clause_width: 0,
            ..LEARNING
        },
    ] {
        let stop = formula.solve_learning(limits).unwrap();
        assert_eq!(stop.verdict, BooleanVerdict::Unknown);
        assert_eq!(stop.cutoff, Some(LearningStop::LearnedStorage));
        assert_eq!(stop.learned_clauses, 0);
    }
}

#[test]
fn learning_counts_a_jump_only_after_the_backtrack_is_complete() {
    let formula = BooleanFormula::new(
        4,
        &[vec![-1, -3, 4], vec![-1, -3, -4], vec![1, 2], vec![1, -2]],
        LIMITS,
    )
    .unwrap();
    for work in 65..=69 {
        let answer = formula
            .solve_learning(LearningLimits {
                work: NonZeroU64::new(work).unwrap(),
                ..LEARNING
            })
            .unwrap();
        assert_eq!(answer.cutoff, Some(LearningStop::Work));
        assert_eq!(answer.work.work, work);
        assert_eq!(answer.nonchronological_jumps, u64::from(work >= 68));
        assert_eq!(answer.learned_clauses, usize::from(work >= 69));
    }
}

#[test]
fn learned_storage_limits_are_inclusive_and_cumulative() {
    let width_three =
        BooleanFormula::new(4, &[vec![-1, -2, -3, 4], vec![-1, -2, -3, -4]], LIMITS).unwrap();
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
        let answer = width_three.solve_learning(limits).unwrap();
        assert_eq!(answer.cutoff, Some(LearningStop::LearnedStorage));
        assert_eq!(answer.learned_clauses, 0);
    }
    let exact_width = width_three
        .solve_learning(LearningLimits {
            learned_clause_width: 3,
            learned_literals: 3,
            ..LEARNING
        })
        .unwrap();
    assert!(matches!(exact_width.verdict, BooleanVerdict::Sat(_)));
    assert_eq!(exact_width.learned_clauses, 1);
    assert_eq!(exact_width.learned_literals, 3);

    let two_units = BooleanFormula::new(
        3,
        &[vec![-2, 3], vec![1, -2, -3], vec![-1, -3], vec![-1, 2]],
        LIMITS,
    )
    .unwrap();
    for limits in [
        LearningLimits {
            learned_clauses: 1,
            ..LEARNING
        },
        LearningLimits {
            learned_literals: 1,
            ..LEARNING
        },
    ] {
        let answer = two_units.solve_learning(limits).unwrap();
        assert_eq!(answer.cutoff, Some(LearningStop::LearnedStorage));
        assert_eq!(answer.learned_clauses, 1);
        assert_eq!(answer.learned_literals, 1);
    }
}

#[test]
fn a_learned_clause_can_exceed_the_width_of_every_input_clause() {
    let halves = 130;
    let decisions = 2 * halves;
    let conflict_switch = decisions + 1;
    let pivot = decisions + 2;
    let variables = 3 * decisions + 2;

    let mut left: Vec<_> = (1..=halves).map(|variable| -variable).collect();
    let mut right: Vec<_> = (halves + 1..=decisions).map(|variable| -variable).collect();
    left.extend([-conflict_switch, pivot]);
    right.extend([-conflict_switch, -pivot]);
    let mut clauses = vec![left, right];
    for variable in 1..=decisions {
        // Two extra occurrences give each premise priority over the switch
        // and pivot. The private auxiliaries never cause an earlier conflict.
        clauses.push(vec![variable, pivot + 2 * variable - 1]);
        clauses.push(vec![variable, pivot + 2 * variable]);
    }
    let formula = BooleanFormula::new(
        variables as usize,
        &clauses,
        ClauseLimits {
            variables: variables as usize,
            clauses: clauses.len(),
            literal_occurrences: clauses.iter().map(Vec::len).sum(),
            clause_width: 256,
        },
    )
    .unwrap();
    let limits = LearningLimits {
        work: NonZeroU64::new(2_000_000).unwrap(),
        learned_clauses: 16,
        learned_literals: 1_024,
        learned_clause_width: 256,
    };
    let limited = formula.solve_learning(limits).unwrap();
    assert_eq!(limited.cutoff, Some(LearningStop::LearnedStorage));
    assert_eq!(limited.learned_clauses, 0);

    let complete = formula
        .solve_learning(LearningLimits {
            learned_clause_width: 512,
            ..limits
        })
        .unwrap();
    let BooleanVerdict::Sat(assignment) = complete.verdict else {
        panic!("expected a complete Boolean assignment");
    };
    assert!(formula.satisfies(&assignment));
    assert_eq!(complete.learned_clauses, 1);
    assert_eq!(complete.learned_literals, decisions as usize + 1);
    assert_eq!(complete.cutoff, None);
}
