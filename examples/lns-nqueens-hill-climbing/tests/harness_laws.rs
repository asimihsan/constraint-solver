// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Harness laws for the hill-climbing n-queens walkthrough.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::NonZeroU64;

use constraint_solver_example_lns_nqueens_hill_climbing::{
    ClimbRecorder, NQueens, attacking_pairs, climb,
};
use constraint_solver_lns::{DeterministicRng, NoopRecorder, TerminalCause};

const fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("test budgets are non-zero")
}

fn rng(seed: u64) -> DeterministicRng {
    DeterministicRng::new(seed)
}

#[test]
fn evaluation_matches_known_boards() {
    // A known 4-queens solution.
    assert_eq!(attacking_pairs(&[1, 3, 0, 2]), 0);
    assert!(NQueens::new(4).evaluate(&[1, 3, 0, 2]).is_feasible());
    // All queens on one row: every pair attacks. C(4, 2) = 6.
    assert_eq!(attacking_pairs(&[0, 0, 0, 0]), 6);
    // The main diagonal: every pair attacks too.
    assert_eq!(attacking_pairs(&[0, 1, 2, 3]), 6);
}

#[test]
fn some_seed_solves_eight_queens_and_the_solution_survives_the_oracle() {
    // First-choice hill climbing solves only a fraction of random starts
    // (Russell & Norvig, 4th ed., §4.1: ~14% without sideways moves), so
    // scan a seed range; the law is that at least one seed reaches a feasible
    // board AND the board passes the independent oracle, not that any
    // particular seed wins.
    let solved = (0_u64..64).find_map(|seed| {
        let report = climb(8, &rng(seed), budget(2_000), NoopRecorder);
        report
            .best
            .score()
            .is_feasible()
            .then(|| report.best.into_state())
    });
    let board = solved.expect("at least one of 64 seeds must solve 8-queens within budget");
    assert_eq!(
        attacking_pairs(&board),
        0,
        "kernel best must pass the oracle"
    );
    assert_eq!(board.len(), 8);
    assert!(board.iter().all(|&row| row < 8));
}

#[test]
fn every_terminal_is_budget_exhaustion_for_boards_with_moves() {
    // MoveOneQueen always proposes for n >= 2, so unsolved seeds must end in
    // budget exhaustion with the whole budget consumed and accounted.
    for seed in 0_u64..8 {
        let report = climb(8, &rng(seed), budget(50), NoopRecorder);
        assert_eq!(report.cause, TerminalCause::BudgetExhausted);
        assert_eq!(report.iterations, 50);
    }
}

#[test]
fn runs_are_deterministic_per_seed() {
    let report_a = climb(8, &rng(11), budget(200), ClimbRecorder::default());
    let report_b = climb(8, &rng(11), budget(200), ClimbRecorder::default());

    assert_eq!(
        report_a.observers.recorder().events(),
        report_b.observers.recorder().events()
    );
    assert_eq!(report_a.cause, report_b.cause);
    assert_eq!(report_a.best.state(), report_b.best.state());
    assert_eq!(report_a.rng, report_b.rng);
}

#[test]
fn different_seeds_diverge_negative_control() {
    // Determinism above would pass vacuously if every run were identical
    // regardless of seed.
    let report_a = climb(8, &rng(1), budget(200), ClimbRecorder::default());
    let report_b = climb(8, &rng(2), budget(200), ClimbRecorder::default());
    assert_ne!(
        report_a.observers.recorder().events(),
        report_b.observers.recorder().events()
    );
}

#[test]
fn best_score_never_exceeds_the_initial_score() {
    for seed in 0_u64..8 {
        let report = climb(8, &rng(seed), budget(200), ClimbRecorder::default());
        let events = report.observers.recorder().events();
        if let Some(constraint_solver_lns::LifecycleEvent::Start(first)) = events.first() {
            assert!(report.best.score() <= first.initial_score);
        }
        assert!(report.best.score() <= report.current.score());
    }
}

/// Universal operator and oracle laws, searched by proptest.
mod properties {
    use proptest::prelude::{ProptestConfig, Strategy, any, prop_assert, prop_assert_eq, proptest};

    use constraint_solver_example_lns_nqueens_hill_climbing::{
        MoveOneQueen, NQueens, attacking_pairs,
    };
    use constraint_solver_lns::{DeterministicRng, ReproducibleRng as _, RunSetupEvaluation};

    /// A board side plus a valid board of that side.
    fn arbitrary_board() -> impl Strategy<Value = (u8, Vec<u8>)> {
        (2_u8..=12).prop_flat_map(|n| {
            proptest::collection::vec(0..n, usize::from(n)).prop_map(move |board| (n, board))
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// The operator law: MoveOneQueen changes exactly one column, to a
        /// different in-range row, and always proposes for n >= 2.
        #[test]
        fn move_one_queen_changes_exactly_one_column_to_a_new_row(
            (n, board) in arbitrary_board(),
            seed in any::<u64>(),
        ) {
            let problem = NQueens::new(n);
            let setup = RunSetupEvaluation::evaluate(&problem, board.clone());
            let current = setup.evaluated();
            let mut rng = DeterministicRng::new(seed).fork("operator-law");
            let (next, evidence) = MoveOneQueen::generate(&problem, current, &mut rng)
                .expect("a board with n >= 2 always has a move");

            prop_assert_eq!(next.len(), board.len());
            let changed: Vec<usize> = board
                .iter()
                .zip(next.iter())
                .enumerate()
                .filter(|(_index, (before, after))| before != after)
                .map(|(index, _rows)| index)
                .collect();
            prop_assert_eq!(changed.len(), 1, "exactly one queen must move");
            let column = changed[0];
            prop_assert_eq!(evidence.column, column);
            prop_assert_eq!(evidence.from, board[column]);
            prop_assert_eq!(evidence.to, next[column]);
            prop_assert!(next[column] < n, "the new row must be on the board");
        }

        /// The oracle's range law: attacking pairs are bounded by C(n, 2),
        /// and the bound is attained by the all-one-row board.
        #[test]
        fn attacking_pairs_is_bounded_by_all_pairs((n, board) in arbitrary_board()) {
            // C(n, 2) as a divide-free sum: 0 + 1 + ... + (n - 1).
            let all_pairs: u32 = (0..u32::from(n)).sum();
            prop_assert!(attacking_pairs(&board) <= all_pairs);
            let one_row = vec![0_u8; usize::from(n)];
            prop_assert_eq!(attacking_pairs(&one_row), all_pairs);
        }
    }
}
