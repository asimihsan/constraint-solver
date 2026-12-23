// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the acceptance-policy arm: the measured stall evidence that
//! armed the acceptance seam, and the seam discharging it.
//!
//! The equivalence laws pin the greedy stall (seed 97 held at one
//! violation for the whole budget). These laws pin the other half: the
//! same declaration, seeds, starts, and budgets under late acceptance
//! walk the plateau and solve — per seed and across the whole pinned
//! scan. Exact counts are asserted, not inequalities alone, so a change
//! in either arm's behavior goes red here before it reaches the runner's
//! published narrative.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_example_lns_nqueens_declared::runner_config::{
    BOARD_SIDE, BUDGET_PER_SEED, COLUMNS_TO_DESTROY, LATE_ACCEPTANCE_HISTORY, SEEDS_TO_SCAN,
};
use constraint_solver_example_lns_nqueens_declared::{RecordedSolveRequest, solve_recorded};
use constraint_solver_example_lns_nqueens_hill_climbing::attacking_pairs;
use constraint_solver_lns::{
    AcceptanceOutcome, AcceptancePolicy, ConflictedK, DestroySchedule, DestroySize,
    DeterministicRng, LifecycleEvent, TerminalCause, TransactionOutcome,
};

#[derive(Clone, Copy, Debug, Default)]
struct AcceptanceCounts {
    decided: u64,
    accepted_non_improving: u64,
}

impl std::ops::AddAssign for AcceptanceCounts {
    fn add_assign(&mut self, rhs: Self) {
        self.decided += rhs.decided;
        self.accepted_non_improving += rhs.accepted_non_improving;
    }
}

fn destroy(columns: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(columns).expect("law fixtures use nonzero sizes"))
}

fn budget(iterations: u64) -> NonZeroU64 {
    NonZeroU64::new(iterations).expect("law fixtures use nonzero budgets")
}

fn history(length: usize) -> NonZeroUsize {
    NonZeroUsize::new(length).expect("law fixtures use nonzero history lengths")
}

/// Runs one seed and recounts the run's acceptance behavior from its own
/// recorded stream, seeded by the run-start record the sink observed.
fn solved(seed: u64, acceptance: &AcceptancePolicy) -> (bool, AcceptanceCounts) {
    let rng = DeterministicRng::new(seed);
    let report = solve_recorded(RecordedSolveRequest {
        n: BOARD_SIDE,
        selector: ConflictedK,
        schedule: DestroySchedule::fixed(destroy(COLUMNS_TO_DESTROY)),
        budget: budget(BUDGET_PER_SEED),
        rng: &rng,
        acceptance: acceptance.clone(),
        stagnation: None,
    });
    let mut counts = AcceptanceCounts::default();
    for event in report.recorder().events() {
        let LifecycleEvent::Transaction(transaction) = event else {
            continue;
        };
        if let TransactionOutcome::Decided(decision) = &transaction.outcome {
            counts.decided += 1;
            counts.accepted_non_improving +=
                u64::from(decision.acceptance == AcceptanceOutcome::AcceptedNonImproving);
        }
    }
    (
        matches!(report.cause, TerminalCause::TargetReached { .. }),
        counts,
    )
}

/// The law: the pinned stall seed — greedy holds it at one violation for
/// the whole budget — solves under late acceptance at the runner's own
/// configuration, at a pinned iteration.
#[test]
fn late_acceptance_walks_the_pinned_stall() {
    let rng = DeterministicRng::new(97);
    let report = solve_recorded(RecordedSolveRequest {
        n: BOARD_SIDE,
        selector: ConflictedK,
        schedule: DestroySchedule::fixed(destroy(COLUMNS_TO_DESTROY)),
        budget: budget(BUDGET_PER_SEED),
        rng: &rng,
        acceptance: AcceptancePolicy::late_acceptance(history(LATE_ACCEPTANCE_HISTORY)),
        stagnation: None,
    });
    assert!(
        matches!(report.cause, TerminalCause::TargetReached { .. }),
        "late acceptance must solve the seed greedy stalls on",
    );
    assert_eq!(report.iterations, 140, "the solving iteration is pinned");
    assert_eq!(attacking_pairs(report.best.state()), 0);
}

/// The law: over the runner's whole pinned scan (one hundred shared
/// seeds, shared starts and budgets), late acceptance strictly improves
/// the greedy solve rate — and both rates are pinned exactly, so this is
/// the runner's published narrative as an executable claim.
///
/// The greedy-like telemetry across the late-acceptance scan must land
/// strictly between zero and every decided iteration: the fitness array
/// degenerates on some iterations (Namazi's measured phenomenon, later
/// gating the diversified variant) but not all — pinning that both
/// regimes actually occur at this configuration.
#[test]
fn late_acceptance_strictly_improves_the_pinned_solve_rate() {
    let greedy = AcceptancePolicy::greedy();
    let late = AcceptancePolicy::late_acceptance(history(LATE_ACCEPTANCE_HISTORY));
    let mut greedy_counts = AcceptanceCounts::default();
    let mut late_counts = AcceptanceCounts::default();
    let mut greedy_solved = 0_u64;
    let mut late_solved = 0_u64;
    for seed in 0..SEEDS_TO_SCAN {
        let (greedy_reached, seed_greedy_counts) = solved(seed, &greedy);
        greedy_counts += seed_greedy_counts;
        if greedy_reached {
            greedy_solved += 1;
        }
        let (late_reached, seed_late_counts) = solved(seed, &late);
        late_counts += seed_late_counts;
        if late_reached {
            late_solved += 1;
        }
    }
    assert_eq!(greedy_solved, 5, "the greedy arm's measured solve count");
    assert_eq!(
        late_solved, 99,
        "the late-acceptance arm's measured solve count"
    );
    assert!(late_solved > greedy_solved);

    assert!(
        greedy_counts.decided > 0,
        "the greedy scan decided something"
    );
    assert_eq!(greedy_counts.accepted_non_improving, 0);
    assert!(late_counts.accepted_non_improving > 0);
    assert!(late_counts.accepted_non_improving < late_counts.decided);
}

/// The measured finding as an executable claim: on this fixture the
/// diversified variant is trajectory-identical to plain late acceptance
/// at the same history — min-conflicts repair proposes essentially no
/// candidates worse than current here, so neither ring is ever consulted
/// for a worsening acceptance and both reduce to sideways hill climbing.
/// The variant's payoff is deferred to quality-bearing landscapes; if
/// this fixture ever starts distinguishing them, this law goes red and
/// the runner should grow the third arm this equivalence currently makes
/// pointless.
#[test]
fn diversified_matches_late_acceptance_on_this_fixture() {
    let run = |seed: u64, policy: AcceptancePolicy| {
        let rng = DeterministicRng::new(seed);
        let report = solve_recorded(RecordedSolveRequest {
            n: BOARD_SIDE,
            selector: ConflictedK,
            schedule: DestroySchedule::fixed(destroy(COLUMNS_TO_DESTROY)),
            budget: budget(BUDGET_PER_SEED),
            rng: &rng,
            acceptance: policy,
            stagnation: None,
        });
        let transactions = report
            .recorder()
            .events()
            .iter()
            .filter_map(|event| match event {
                LifecycleEvent::Transaction(transaction) => Some(transaction.clone()),
                LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
            })
            .collect::<Vec<_>>();
        (transactions, report.iterations)
    };
    let (diversified, diversified_iterations) = run(
        97,
        AcceptancePolicy::diversified_late_acceptance(history(LATE_ACCEPTANCE_HISTORY)),
    );
    let (late, late_iterations) = run(
        97,
        AcceptancePolicy::late_acceptance(history(LATE_ACCEPTANCE_HISTORY)),
    );
    assert_eq!(diversified, late);
    assert_eq!(diversified_iterations, late_iterations);
    assert_eq!(
        late_iterations, 140,
        "both walk the stall at the pinned iteration"
    );

    // The claim is scan-wide, so the pin is scan-wide: every seed the
    // runner publishes replays identically under both variants.
    for seed in 0..SEEDS_TO_SCAN {
        let (diversified_events, _) = run(
            seed,
            AcceptancePolicy::diversified_late_acceptance(history(LATE_ACCEPTANCE_HISTORY)),
        );
        let (late_events, _) = run(
            seed,
            AcceptancePolicy::late_acceptance(history(LATE_ACCEPTANCE_HISTORY)),
        );
        assert_eq!(
            diversified_events, late_events,
            "seed {seed} distinguishes the variants"
        );
    }
}
