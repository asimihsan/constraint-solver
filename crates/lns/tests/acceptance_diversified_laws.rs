// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of Diversified Late Acceptance Search (Namazi et al. 2018).
//!
//! The diversified variant differs from plain late acceptance in one
//! place — its replacement rule — so these laws pin exactly that: a slot
//! *rises* to a worse post-decision current, keeping room for worsening
//! moves that a saturating array would refuse, and *falls* only on a
//! strictly improving move.
//!
//! Two hand-computed trajectories carry the rising-slot rule and the
//! maximum's retirement, and a reference implementation transcribed
//! directly from the paper's Fig. 2 checks the engine universally over
//! generated trajectories and history lengths.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

mod support;

use std::num::NonZeroUsize;

use constraint_solver_lns::{
    AcceptanceOutcome as Outcome, AcceptancePolicy, FeasibilityFirstScore, LifecycleEvent,
    NoPolicy, NoQuality, StoppingRule, TransactionEvent, TransactionOutcome, ViolationCount,
};

use support::{Countdown, CountdownReport, Script, fixture_engine_configured};

type Score = FeasibilityFirstScore<NoQuality>;

fn score(violations: u32) -> Score {
    FeasibilityFirstScore::new(ViolationCount::new(violations), NoQuality)
}

fn history(length: usize) -> NonZeroUsize {
    NonZeroUsize::new(length).expect("law fixtures use nonzero history lengths")
}

/// The decided fields of an event, for trajectory assertions.
fn decided(event: &TransactionEvent<Countdown>) -> (Outcome, Score, Score, Score) {
    let inner = match &event.outcome {
        TransactionOutcome::Decided(inner) => Some(inner),
        TransactionOutcome::Passed(_) | TransactionOutcome::Exhausted(_) => None,
    }
    .expect("acceptance-law trajectories contain only decided transactions");
    (
        inner.acceptance,
        inner.candidate_score,
        Countdown::evaluate(inner.current.key),
        inner.best_score,
    )
}

/// Runs a scripted trajectory under a policy and returns the recorded
/// decided transactions and terminal result.
fn run_script(
    initial: u32,
    steps: &[u32],
    iterations: u64,
    policy: &AcceptancePolicy,
) -> (Vec<TransactionEvent<Countdown>>, CountdownReport<NoPolicy>) {
    let report = fixture_engine_configured(
        Script::new(steps.iter().copied()),
        initial,
        iterations,
        7,
        StoppingRule::none(),
        policy.clone(),
    )
    .run_to_terminal();
    let events = report
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => match transaction.outcome {
                TransactionOutcome::Decided(_) => Some(transaction.as_ref().clone()),
                TransactionOutcome::Passed(_) | TransactionOutcome::Exhausted(_) => None,
            },
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect();
    (events, report)
}

/// The hand-computed diversified-late-acceptance trajectory (Namazi
/// et al. 2018, Fig. 2), history length two, every array transition
/// worked out beside the assertion it licenses.
///
/// One mutant is *provably unpinnable*: widening the sideways clause
/// from exact equality to at-most is behaviorally equivalent, because a
/// strictly improving candidate always sits below the array maximum
/// (the maximum never drops below the current score) and is accepted by
/// the maximum clause regardless.
#[test]
fn diversified_late_acceptance_follows_the_fitness_array() {
    // Initial 10, L=2: ring [10, 10], max 10, slots-at-max 2.
    // it1  slot0: 4 < max 10 -> NewBest;  4 < ring[0] and improving:
    //             ring [4, 10], slots-at-max 1
    // it2  slot1: 7 < 10 -> AcceptedNonImproving (worse than current 4);
    //             post 7 not > 10, 7 < 10 but move worsened: no change
    // it3  slot0: 12 rejected (neither equal to 7 nor < max 10);
    //             post 7 > ring[0] 4 -> ring [7, 10]  (the rise)
    // it4  slot1: 7 = current 7 -> AcceptedNonImproving (sideways)
    // it5  slot0: 9 < 10 -> AcceptedNonImproving; post 9 > 7 -> ring [9, 10]
    // it6  slot1: 11 rejected (11 = 9? no; 11 < 10? no — the ceiling)
    // it7  slot0: 3 < 10 -> NewBest; 3 < 9 and improving, slot not the
    //             max: ring [3, 10]
    // it8  slot1: 8 < 10 -> AcceptedNonImproving
    // it9  slot0: 2 < 10 -> NewBest; ring [2, 10]
    // it10 slot1: 1 < 10 -> NewBest; 1 < 10 and improving, slot IS the
    //             last max -> counter 0 -> rescan: ring [2, 1], max 2
    let (events, report) = run_script(
        10,
        &[4, 7, 12, 7, 9, 11, 3, 8, 2, 1],
        20,
        &AcceptancePolicy::diversified_late_acceptance(history(2)),
    );

    let outcomes: Vec<Outcome> = events.iter().map(|event| decided(event).0).collect();
    assert_eq!(
        outcomes,
        vec![
            Outcome::NewBest,
            Outcome::AcceptedNonImproving,
            Outcome::Rejected,
            Outcome::AcceptedNonImproving,
            Outcome::AcceptedNonImproving,
            Outcome::Rejected,
            Outcome::NewBest,
            Outcome::AcceptedNonImproving,
            Outcome::NewBest,
            Outcome::NewBest,
        ]
    );
    assert_eq!(report.best.score(), score(1));
    assert_eq!(report.current.score(), score(1));
}

/// The law: the rising-slot rule is load-bearing — a rescan after a new
/// best recomputes the maximum from slots the rises kept high, and a
/// later worse candidate is accepted through exactly that headroom.
/// Removing the rise (the closest plausible implementation slip) makes
/// iteration 5 reject.
#[test]
fn the_rising_slot_keeps_room_for_worsening_moves() {
    // Initial 10, L=2: ring [10, 10], max 10.
    // it1 slot0: 8 -> NewBest; ring [8, 10], slots-at-max 1
    // it2 slot1: 9 < 10 -> AcceptedNonImproving (worse); no slot change
    // it3 slot0: 12 rejected; post 9 > 8 -> ring [9, 10]   (the rise)
    // it4 slot1: 7 -> NewBest; 7 < 10, improving, last max slot ->
    //            rescan: ring [9, 7], max 9
    //            (without the rise: ring [8, 7], max 8)
    // it5 slot0: 8: not equal to 7; 8 < max 9 -> ACCEPTED (worse) —
    //            rejected under the no-rise mutant, where the max is 8.
    let (events, _report) = run_script(
        10,
        &[8, 9, 12, 7, 8],
        20,
        &AcceptancePolicy::diversified_late_acceptance(history(2)),
    );
    let outcomes: Vec<Outcome> = events.iter().map(|event| decided(event).0).collect();
    assert_eq!(
        outcomes,
        vec![
            Outcome::NewBest,
            Outcome::AcceptedNonImproving,
            Outcome::Rejected,
            Outcome::NewBest,
            Outcome::AcceptedNonImproving,
        ]
    );
}

/// The law: exact maximum-count tracking is what retires the maximum at
/// the right moment. The trajectory rises a slot to a value below the
/// maximum, then falls the last truly-maximal slot: exact counting
/// rescans there (the maximum drops to the risen value) and the next
/// candidate is rejected; a counter that also counted the below-maximum
/// rise would skip the rescan, keep the stale high maximum, and accept
/// it — the overcount mutant this pins red.
#[test]
fn the_maximum_retires_when_its_last_slot_falls() {
    // Initial 10, L=2: ring [10, 10], max 10.
    // it1 slot0: 4 -> NewBest; fall: ring [4, 10], one max slot left
    // it2 slot1: 6 < 10 -> AcceptedNonImproving (worse); no slot change
    // it3 slot0: 12 rejected; post 6 > 4 -> ring [6, 10]  (rise below max)
    // it4 slot1: 3 -> NewBest; the last max slot falls -> rescan:
    //            ring [6, 3], max 6
    // it5 slot0: 8: not equal to 3; 8 < 6? no -> REJECTED (an overcount
    //            would have kept max 10 and accepted)
    let (events, _report) = run_script(
        10,
        &[4, 6, 12, 3, 8],
        20,
        &AcceptancePolicy::diversified_late_acceptance(history(2)),
    );
    let outcomes: Vec<Outcome> = events.iter().map(|event| decided(event).0).collect();
    assert_eq!(
        outcomes,
        vec![
            Outcome::NewBest,
            Outcome::AcceptedNonImproving,
            Outcome::Rejected,
            Outcome::NewBest,
            Outcome::Rejected,
        ]
    );
}

/// Fig. 2 of Namazi et al. 2018, simulated naively: the reference the
/// engine's diversified variant is universally compared against.
fn reference_diversified_outcomes(initial: u32, length: usize, candidates: &[u32]) -> Vec<Outcome> {
    let mut ring = vec![initial; length];
    let mut current = initial;
    let mut best = initial;
    let mut slot = 0_usize;
    let mut outcomes = Vec::new();
    for candidate in candidates.iter().copied() {
        let ring_max = *ring.iter().max().expect("the ring is non-empty");
        let previous = current;
        let accepted = candidate == current || candidate < ring_max;
        let outcome = if !accepted {
            Outcome::Rejected
        } else if candidate < best {
            best = candidate;
            Outcome::NewBest
        } else if candidate < current {
            Outcome::ImprovedCurrent
        } else {
            Outcome::AcceptedNonImproving
        };
        if accepted {
            current = candidate;
        }
        // Fig. 2's two replacement rules assign the same value; the rise
        // is unconditional on direction, the fall gated on improvement.
        if current > ring[slot] || (current < ring[slot] && current < previous) {
            ring[slot] = current;
        }
        slot += 1;
        if slot == length {
            slot = 0;
        }
        outcomes.push(outcome);
    }
    outcomes
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(256))]

    /// The law, universally quantified: over arbitrary scripted
    /// trajectories and history lengths, the diversified variant's
    /// outcome sequence equals the naive Fig. 2 reference, which tracks
    /// the maximum by full rescan on every step.
    #[test]
    fn diversified_late_acceptance_agrees_with_the_reference(
        initial in 0_u32..30,
        length in 1_usize..8,
        candidates in proptest::collection::vec(0_u32..30, 0..40),
    ) {
        let (events, _report) = run_script(
            initial,
            &candidates,
            u64::try_from(candidates.len()).expect("trajectory lengths fit in u64") + 1,
            &AcceptancePolicy::diversified_late_acceptance(history(length)),
        );
        let observed: Vec<Outcome> = events.iter().map(|event| decided(event).0).collect();
        let expected = reference_diversified_outcomes(initial, length, &candidates);
        proptest::prop_assert_eq!(observed, expected);
    }
}
