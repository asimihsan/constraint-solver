// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! The equivalence law between the two n-queens formulations, closing
//! the walkthrough's loop: the declared constraint-satisfaction problem
//! and the hand-written attacking-pairs oracle agree — same instance,
//! same violation count, one truth. The agreement is proven two ways:
//! exhaustively over every 4-queens total assignment, and by a sampled
//! property over 8-queens boards.
//!
//! Plus the declared walkthrough's own endings: determinism per seed
//! with a divergence control, and a pinned seed the library solves.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_nqueens_declared::{
    RecordedSolveRequest, n_queens, solve_recorded,
};
use constraint_solver_example_lns_nqueens_hill_climbing::attacking_pairs;
use constraint_solver_lns::{
    AcceptancePolicy, ConflictedK, DestroySchedule, DestroySize, DeterministicRng, Evaluation as _,
    EvaluationContext, Problem as _, TerminalCause,
};

fn destroy(columns: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(columns).expect("test destroy sizes are non-zero"))
}

fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("test budgets are non-zero")
}

mod equivalence {
    use super::{attacking_pairs, n_queens};
    use constraint_solver_lns::{Evaluation as _, EvaluationContext, Problem as _};
    use proptest::prelude::{ProptestConfig, Strategy, prop_assert_eq, proptest};

    /// Boards over every total assignment — row conflicts included, so
    /// the declared formulation is exercised beyond the permutation
    /// subspace the destroy/repair walkthrough confines itself to.
    fn boards(side: u8) -> impl Strategy<Value = Vec<u8>> {
        proptest::collection::vec(0..side, usize::from(side))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// THE equivalence law, sampled: the declaration's derived
        /// violation count equals the hand-written oracle's
        /// attacking-pair count on 256 sampled 8-queens boards (the
        /// exhaustive companion below covers every 4-queens board). One
        /// no-attack constraint per pair makes the counts comparable
        /// one to one.
        #[test]
        fn declared_violations_equal_the_attacking_pairs_oracle(board in boards(8)) {
            let (declared, _) = n_queens(8).evaluate_with_work(&board, EvaluationContext::RunSetup);
            prop_assert_eq!(
                declared.score().violations().get(),
                attacking_pairs(&board),
            );
            // The conflict set and the score speak of the same board.
            prop_assert_eq!(
                declared.conflicts().len(),
                usize::try_from(attacking_pairs(&board)).expect("fits"),
            );
        }
    }
}

#[test]
fn the_formulations_agree_on_every_4_queens_board() {
    // Exhaustive, not sampled: all 4^4 = 256 total assignments of the
    // 4-queens declaration against the oracle, so the equivalence claim
    // holds unconditionally on a genuinely enumerable instance.
    let problem = n_queens(4);
    for first in 0..4_u8 {
        for second in 0..4_u8 {
            for third in 0..4_u8 {
                for fourth in 0..4_u8 {
                    let board = vec![first, second, third, fourth];
                    assert_eq!(
                        problem
                            .evaluate_with_work(&board, EvaluationContext::RunSetup)
                            .0
                            .score()
                            .violations()
                            .get(),
                        attacking_pairs(&board),
                    );
                }
            }
        }
    }
}

#[test]
fn a_solved_board_has_no_conflicts_in_either_formulation() {
    // A known 8-queens solution: both formulations must call it perfect.
    let solution = vec![2_u8, 4, 1, 7, 0, 6, 3, 5];
    assert_eq!(attacking_pairs(&solution), 0);
    assert!(
        n_queens(8)
            .evaluate_with_work(&solution, EvaluationContext::RunSetup)
            .0
            .conflicts()
            .is_empty()
    );
}

#[test]
fn declared_runs_are_deterministic_per_seed() {
    let run = |seed: u64| {
        let rng = DeterministicRng::new(seed);
        let report = solve_recorded(RecordedSolveRequest {
            n: 10,
            selector: ConflictedK,
            schedule: DestroySchedule::fixed(destroy(2)),
            budget: budget(300),
            rng: &rng,
            acceptance: AcceptancePolicy::greedy(),
            stagnation: None,
        });
        (report.recorder().events().to_vec(), report)
    };
    let (events_a, report_a) = run(3);
    let (events_b, report_b) = run(3);
    assert_eq!(events_a, events_b);
    assert_eq!(report_a.best.state(), report_b.best.state());
    assert_eq!(report_a.rng, report_b.rng);

    // Negative control: another seed diverges.
    let (events_c, _) = run(4);
    assert_ne!(events_a, events_c);
}

#[test]
fn the_library_solves_a_pinned_seed() {
    // Seed 96 at the runner's own budget: the declaration alone is
    // enough for the library to solve 16-queens, ending at the solving
    // iteration with the unspent budget preserved.
    let rng = DeterministicRng::new(96);
    let report = solve_recorded(RecordedSolveRequest {
        n: 16,
        selector: ConflictedK,
        schedule: DestroySchedule::fixed(destroy(2)),
        budget: budget(2_000),
        rng: &rng,
        acceptance: AcceptancePolicy::greedy(),
        stagnation: None,
    });
    assert!(
        matches!(report.cause, TerminalCause::TargetReached { .. }),
        "seed 96 must solve 16-queens within 2000 iterations",
    );
    assert_eq!(attacking_pairs(report.best.state()), 0);
}

#[test]
fn the_designed_stall_is_a_near_miss_plateau() {
    // The walkthrough's documented limitation, pinned: under greedy
    // acceptance a min-conflicts reassignment that only ties the current
    // violation count is rejected, so runs stall on plateaus that the
    // textbook algorithm (which accepts sideways moves unconditionally)
    // walks through. The stall is a near miss — one violation from a
    // solution — not chaos; this measured landscape is the evidence that
    // armed the acceptance seam, and `acceptance_laws.rs` pins the same
    // seed solving under late acceptance.
    let rng = DeterministicRng::new(97);
    let report = solve_recorded(RecordedSolveRequest {
        n: 16,
        selector: ConflictedK,
        schedule: DestroySchedule::fixed(destroy(2)),
        budget: budget(2_000),
        rng: &rng,
        acceptance: AcceptancePolicy::greedy(),
        stagnation: None,
    });
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(
        report.best.score().violations().get(),
        1,
        "seed 97 stalls exactly one violation from a solution",
    );
}

#[test]
fn a_stagnation_bound_ends_the_stall_early() {
    // The named lever for the stall above: the same seed under a
    // stagnation bound ends `Stagnated` long before the budget horizon,
    // with the same near-miss best retained. `stagnation` is the solve
    // entry's one optional argument — this law is what keeps it real.
    let rng = DeterministicRng::new(97);
    let report = solve_recorded(RecordedSolveRequest {
        n: 16,
        selector: ConflictedK,
        schedule: DestroySchedule::fixed(destroy(2)),
        budget: budget(2_000),
        rng: &rng,
        acceptance: AcceptancePolicy::greedy(),
        stagnation: Some(budget(100)),
    });
    assert!(
        matches!(report.cause, TerminalCause::Stagnated { .. }),
        "a 100-iteration stagnation bound must end seed 97's stalled run",
    );
    assert!(report.iterations < 2_000);
    assert_eq!(report.best.score().violations().get(), 1);
}
