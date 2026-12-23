// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Harness laws for the permutation-repair n-queens walkthrough.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_nqueens_hill_climbing::{attacking_pairs, climb};
use constraint_solver_example_lns_nqueens_permutation::{
    PermutationConfiguration, PermutationNQueens, diagonal_pairs, solve,
};
use constraint_solver_lns::{DestroySize, DeterministicRng, NoopRecorder, RecordingRecorder};

type Recorder = RecordingRecorder<PermutationConfiguration, PermutationNQueens>;

const fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("test budgets are non-zero")
}

fn destroy(columns: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(columns).expect("test destroy sizes are non-zero"))
}

fn rng(seed: u64) -> DeterministicRng {
    DeterministicRng::new(seed)
}

fn is_permutation(board: &[u8], n: u8) -> bool {
    let mut sorted = board.to_vec();
    sorted.sort_unstable();
    sorted == (0..n).collect::<Vec<u8>>()
}

#[test]
fn evaluation_matches_known_boards() {
    // A known 4-queens solution.
    assert_eq!(diagonal_pairs(&[1, 3, 0, 2]), 0);
    // The main diagonal: every pair attacks. C(4, 2) = 6.
    assert_eq!(diagonal_pairs(&[0, 1, 2, 3]), 6);
    // Negative control for the encoding claim: on a NON-permutation board
    // the diagonal oracle must diverge from the full oracle, because only
    // the full oracle sees row conflicts. If the two agreed here, the
    // consistency property below would be vacuous.
    assert_eq!(diagonal_pairs(&[0, 0]), 0);
    assert_eq!(attacking_pairs(&[0, 0]), 1);
}

#[test]
fn lns_solves_seeds_hill_climbing_leaves_unsolved() {
    // The motivation payoff, pinned: on these seeds (verified at authoring
    // time; across 100 seeds the split was hill climbing 2 solved vs LNS 59)
    // first-choice hill climbing does not solve within the budget while LNS
    // with a 4-column destroy does, on the same iteration budget. "Unsolved
    // within budget" is the exact claim: a first-choice run never certifies
    // that no improving single-queen move existed.
    for seed in [3_u64, 4, 5] {
        let climb_report = climb(16, &rng(seed), budget(2_000), NoopRecorder);
        assert!(
            !climb_report.best.score().is_feasible(),
            "seed {seed}: hill climbing must fail to solve within budget \
             for this KAT to mean anything",
        );

        let lns_report = solve(16, destroy(4), &rng(seed), budget(2_000), NoopRecorder);
        let best = lns_report.best.state();
        assert!(
            lns_report.best.score().is_feasible(),
            "seed {seed}: lns must solve where hill climbing did not",
        );
        assert_eq!(
            attacking_pairs(best),
            0,
            "seed {seed}: the solution must pass the independent full oracle",
        );
        assert!(
            is_permutation(best, 16),
            "seed {seed}: the solution must still be a permutation",
        );
    }
}

#[test]
fn runs_are_deterministic_per_seed() {
    let report_a = solve(12, destroy(3), &rng(11), budget(300), Recorder::default());
    let report_b = solve(12, destroy(3), &rng(11), budget(300), Recorder::default());

    assert_eq!(report_a.recorder().events(), report_b.recorder().events());
    assert_eq!(report_a.cause, report_b.cause);
    assert_eq!(report_a.best.state(), report_b.best.state());
    assert_eq!(report_a.rng, report_b.rng);
}

#[test]
fn different_seeds_diverge_negative_control() {
    // Determinism above would pass vacuously if every run were identical
    // regardless of seed.
    let report_a = solve(12, destroy(3), &rng(1), budget(300), Recorder::default());
    let report_b = solve(12, destroy(3), &rng(2), budget(300), Recorder::default());
    assert_ne!(report_a.recorder().events(), report_b.recorder().events());
}

/// Universal repair and oracle laws, searched by proptest.
mod properties {
    use std::num::NonZeroUsize;

    use proptest::prelude::{ProptestConfig, any, prop_assert, prop_assert_eq, proptest};

    use constraint_solver_example_lns_nqueens_hill_climbing::attacking_pairs;
    use constraint_solver_example_lns_nqueens_permutation::{
        PermutationNQueens, RepermuteColumns, RepermuteWorkspace, diagonal_pairs,
        random_permutation,
    };
    use constraint_solver_lns::{
        DeclaredAction, DestroySize, DeterministicRng, Problem as _, RandomK, Repair as _,
        ReproducibleRng as _, RunSetupEvaluation,
    };

    use super::is_permutation;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// The repair law: the permutation invariant is closed under the
        /// operator for every board side and every destroy size, including
        /// sizes larger than the board.
        #[test]
        fn repair_preserves_the_permutation_invariant(
            n in 1_u8..=16,
            columns in 1_usize..=32,
            seed in any::<u64>(),
        ) {
            let problem = PermutationNQueens::new(n);
            let mut rng = DeterministicRng::new(seed).fork("repair-law");
            let board = random_permutation(n, &mut rng);
            prop_assert!(is_permutation(&board, n), "the starting board must be valid");
            let current = RunSetupEvaluation::evaluate(&problem, board).into_parts().0;
            let destroy = DestroySize::new(
                NonZeroUsize::new(columns).expect("range starts at one"),
            );
            let requested = problem.requested_scope(&DeclaredAction { destroy });

            let repair = RepermuteColumns::new(RandomK);
            let mut workspace = RepermuteWorkspace::<()>::default();
            let next = match repair.repair(
                constraint_solver_lns::RepairContext {
                    problem: &problem,
                    current: &current,
                    destroy,
                    requested: &requested,
                    rng: &mut rng,
                },
                &mut workspace,
            ) {
                constraint_solver_lns::RepairResult::Candidate { materialized, .. } => {
                    Some(materialized.state)
                }
                constraint_solver_lns::RepairResult::RealizationPassed { .. }
                | constraint_solver_lns::RepairResult::RealizationFailed { .. }
                | constraint_solver_lns::RepairResult::RealizationUnavailable { .. }
                | constraint_solver_lns::RepairResult::RepairConstructionFailed { .. }
                | constraint_solver_lns::RepairResult::RepairConstructionUnavailable { .. }
                | constraint_solver_lns::RepairResult::BackendFailed { .. }
                | constraint_solver_lns::RepairResult::BackendUnavailable { .. }
                | constraint_solver_lns::RepairResult::MaterializationFailed { .. }
                | constraint_solver_lns::RepairResult::MaterializationUnavailable { .. } => None,
            }
            .expect("this repair always returns a candidate");
            prop_assert!(
                is_permutation(&next, n),
                "repair must return a permutation of 0..n",
            );
        }

        /// The oracle-consistency law: on permutation boards the row
        /// contribution is structurally zero, so the diagonal-only oracle
        /// must agree exactly with the full attacking-pairs oracle. (The
        /// known-board KAT holds the negative control: on non-permutation
        /// boards the oracles diverge.)
        #[test]
        fn diagonal_oracle_matches_full_oracle_on_permutations(
            n in 1_u8..=16,
            seed in any::<u64>(),
        ) {
            let mut rng = DeterministicRng::new(seed).fork("oracle-law");
            let board = random_permutation(n, &mut rng);
            prop_assert_eq!(diagonal_pairs(&board), attacking_pairs(&board));
        }
    }
}

#[path = "harness_laws/selector_composition_properties.rs"]
mod selector_composition_properties;
