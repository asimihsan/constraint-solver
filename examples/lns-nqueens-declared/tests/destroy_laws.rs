// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the destroy-schedule arm: the runner's published comparison
//! between a fixed destroy size and the reactive schedule, as
//! executable claims.
//!
//! Three pins. The scan-wide solve rates under random-k freeing, exact,
//! so the "reactive strictly improves on its own starting size" claim
//! is the measured narrative and not an inequality that would survive a
//! regression. The pinned seed's size staircase, replayed from the
//! recorded event stream, so the growth rule's published trajectory is
//! the one the run actually walked. And the clamp: the same schedule
//! under conflicted-k freeing gains nothing, because the freeing rule
//! caps the freed set at the conflicted pool and a near-miss plateau
//! has too few conflicted columns for a grown size to change the move.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_nqueens_declared::runner_config::{
    BOARD_SIDE, BUDGET_PER_SEED, COLUMNS_TO_DESTROY, REACTIVE_CEILING, SEEDS_TO_SCAN,
    STAIRCASE_SEED,
};
use constraint_solver_example_lns_nqueens_declared::{
    RecordedSolveRequest, reactive_schedule, solve_recorded, staircase,
};
use constraint_solver_lns::{
    AcceptancePolicy, ConflictedK, CspProblem, DestroySchedule, DestroySize, DeterministicRng,
    RandomK, SelectFreed, TerminalCause,
};

fn fixed_schedule() -> DestroySchedule {
    DestroySchedule::fixed(DestroySize::new(
        NonZeroUsize::new(COLUMNS_TO_DESTROY).expect("the published destroy size is non-zero"),
    ))
}

fn budget() -> NonZeroU64 {
    NonZeroU64::new(BUDGET_PER_SEED).expect("the published budget is non-zero")
}

fn solved<S>(seed: u64, selector: S, schedule: DestroySchedule) -> bool
where
    S: SelectFreed<CspProblem<u8>>,
{
    let rng = DeterministicRng::new(seed);
    let report = solve_recorded(RecordedSolveRequest {
        n: BOARD_SIDE,
        selector,
        schedule,
        budget: budget(),
        rng: &rng,
        acceptance: AcceptancePolicy::greedy(),
        stagnation: None,
    });
    matches!(report.cause, TerminalCause::TargetReached { .. })
}

/// The law: over the runner's whole pinned scan under random-k freeing,
/// the reactive schedule strictly improves the solve rate of a fixed
/// schedule at its own starting size, and comes within one solve of a
/// fixed schedule at its ceiling — the sweep's best size, which the
/// reactive schedule was never told. All three rates are pinned
/// exactly, so both halves of the published "nearly matches the best
/// fixed size without knowing it" claim are executable.
#[test]
fn the_reactive_schedule_strictly_improves_the_pinned_solve_rate() {
    let ceiling_schedule = || {
        DestroySchedule::fixed(DestroySize::new(
            NonZeroUsize::new(REACTIVE_CEILING).expect("the published ceiling is non-zero"),
        ))
    };
    let mut fixed_solved = 0_u64;
    let mut ceiling_solved = 0_u64;
    let mut reactive_solved = 0_u64;
    for seed in 0..SEEDS_TO_SCAN {
        if solved(seed, RandomK, fixed_schedule()) {
            fixed_solved += 1;
        }
        if solved(seed, RandomK, ceiling_schedule()) {
            ceiling_solved += 1;
        }
        if solved(seed, RandomK, reactive_schedule()) {
            reactive_solved += 1;
        }
    }
    assert_eq!(fixed_solved, 27, "the fixed arm's measured solve count");
    assert_eq!(
        ceiling_solved, 56,
        "the fixed-at-the-ceiling arm's measured solve count"
    );
    assert_eq!(
        reactive_solved, 55,
        "the reactive arm's measured solve count"
    );
    assert!(reactive_solved > fixed_solved);
    assert!(ceiling_solved.abs_diff(reactive_solved) <= 1);
}

/// The law: the runner's narrated staircase is the trajectory the
/// pinned seed actually walked — replayed from the recorded event
/// stream, it climbs from the starting size to the ceiling with no
/// reset after the first growth step, breaks the plateau there, and
/// solves at the pinned iteration; the same seed under the fixed
/// schedule spends its whole budget unsolved. The first tread runs 63
/// iterations, not the stall bound's 50: the early new bests of the
/// descent keep resetting the stall count while the size already sits
/// at its starting value, so the resets are invisible in the size
/// sequence until the search stops improving — growth begins only
/// once the plateau does.
#[test]
fn the_pinned_staircase_climbs_to_the_ceiling_and_solves() {
    let rng = DeterministicRng::new(STAIRCASE_SEED);
    let report = solve_recorded(RecordedSolveRequest {
        n: BOARD_SIDE,
        selector: RandomK,
        schedule: reactive_schedule(),
        budget: budget(),
        rng: &rng,
        acceptance: AcceptancePolicy::greedy(),
        stagnation: None,
    });
    assert!(
        matches!(report.cause, TerminalCause::TargetReached { .. }),
        "the narrated seed must solve under the reactive schedule",
    );
    assert_eq!(report.iterations, 407, "the solving iteration is pinned");

    let steps = staircase(reactive_schedule(), report.recorder().events());
    assert_eq!(
        steps,
        [
            (2, 63),
            (3, 50),
            (4, 50),
            (5, 50),
            (6, 50),
            (7, 50),
            (8, 94)
        ],
        "the published staircase is the replayed one",
    );

    assert!(
        !solved(STAIRCASE_SEED, RandomK, fixed_schedule()),
        "the growth must be what rescues this seed: fixed at the starting \
         size leaves it unsolved",
    );
}

/// The law: growth is inert under conflicted-k freeing. Scan-wide the
/// reactive schedule solves exactly the fixed arm's five (the count
/// `acceptance_laws.rs` pins for greedy at the starting size), and on
/// the pinned stall seed the staircase reaches the ceiling while the
/// run still ends budget-exhausted one violation from a solution —
/// the freeing rule caps the freed set at the conflicted pool, so the
/// grown size never changes the move on a near-miss plateau.
#[test]
fn conflicted_k_freeing_clamps_the_grown_neighborhood() {
    let reactive_solved = (0..SEEDS_TO_SCAN)
        .filter(|&seed| solved(seed, ConflictedK, reactive_schedule()))
        .count();
    assert_eq!(
        reactive_solved, 5,
        "growth buys nothing the fixed conflicted-k arm did not already have",
    );

    let rng = DeterministicRng::new(97);
    let report = solve_recorded(RecordedSolveRequest {
        n: BOARD_SIDE,
        selector: ConflictedK,
        schedule: reactive_schedule(),
        budget: budget(),
        rng: &rng,
        acceptance: AcceptancePolicy::greedy(),
        stagnation: None,
    });
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(
        report.best.score().violations().get(),
        1,
        "the stall seed still holds one violation from a solution",
    );
    let steps = staircase(reactive_schedule(), report.recorder().events());
    let max_size = steps
        .iter()
        .map(|&(size, _)| size)
        .max()
        .expect("a budget-exhausted run has iterations");
    assert_eq!(
        max_size, REACTIVE_CEILING,
        "the schedule visibly reaches its ceiling and it changes nothing",
    );
}
