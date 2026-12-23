// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of acceptance policies.
//!
//! Greedy is the default and the boundary: installing it explicitly changes
//! nothing, bit for bit. Late acceptance is pinned against hand-computed
//! fitness-array trajectories: worse candidates enter exactly through the
//! history clause (strictly better than the slot, never equal), the
//! best-so-far checkpoint survives accepted-worse iterations, a unit
//! history degenerates to sideways-accepting hill climbing, and the
//! lifecycle stream records each resulting decision exactly once.

#![allow(
    clippy::expect_used,
    reason = "law tests fail loudly when their own scaffolding is invalid"
)]

mod support;

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::{
    AcceptanceOutcome as Outcome, AcceptancePolicy, AcceptanceReplay, FeasibilityFirstScore,
    LifecycleEvent, NoPolicy, NoQuality, StoppingRule, TerminalCause, TransactionEvent,
    TransactionOutcome, ViolationCount,
};

use support::{
    Countdown, CountdownReport, RandomStep, Script, StepUp, drive_with_grants,
    fixture_engine_configured,
};

type Score = FeasibilityFirstScore<NoQuality>;

fn score(violations: u32) -> Score {
    FeasibilityFirstScore::new(ViolationCount::new(violations), NoQuality)
}

fn history(length: usize) -> NonZeroUsize {
    NonZeroUsize::new(length).expect("law fixtures use nonzero history lengths")
}

/// Runs a scripted trajectory under a policy and returns its decided
/// transactions and terminal result.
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
            LifecycleEvent::Transaction(transaction)
                if matches!(transaction.outcome, TransactionOutcome::Decided(_)) =>
            {
                Some(transaction.as_ref().clone())
            }
            LifecycleEvent::Start(_)
            | LifecycleEvent::Transaction(_)
            | LifecycleEvent::Terminal(_) => None,
        })
        .collect();
    (events, report)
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

/// The hand-computed late-acceptance trajectory: history length two over a
/// scripted candidate sequence, with every fitness-array transition worked
/// out beside the assertion it licenses.
///
/// The sequence is engineered so the recorded mutation targets flip at
/// least one decision: a candidate exactly equal to the slot while worse
/// than current (iteration 6) pins the history comparison as strict, and
/// the accepted-worse iteration (2) pins the best-so-far checkpoint.
///
/// One mutant is *deliberately not pinned*: shifting the slot index by a
/// constant (`(k + c) % L`) is a relabeling symmetry of the algorithm —
/// the array starts uniform and slot identity has no external meaning, so
/// no trajectory can distinguish it (verified: the `+1` mutant passes
/// every law here, and must). The observable index defects are the wrong
/// modulus (an off-by-one *history length*) and advancing the index only
/// on accepted iterations; both are killed by the direct outcome sequence.
#[test]
fn late_acceptance_follows_the_fitness_array() {
    // Initial 10, L=2: ring [10, 10].
    // it1 slot0: 4 <= 10           -> NewBest;              ring [4, 10]
    // it2 slot1: 7 <= 4? no; 7 < 10 -> AcceptedNonImproving; ring [4, 7]
    //            (current 7, best stays 4: the checkpoint law)
    // it3 slot0: 7 <= 7            -> AcceptedNonImproving; ring unchanged
    // it4 slot1: 8 <= 7? no; 8 < 7? no -> Rejected
    // it5 slot0: 5 <= 7            -> ImprovedCurrent (5 > best 4)
    // it6 slot1: 7 <= 5? no; 7 < 7? NO (strict) -> Rejected
    // it7 slot0: 6 <= 5? no; 6 < 4? no -> Rejected
    // it8 slot1: 3 <= 5            -> NewBest;              ring [4, 3]
    // it9 slot0: 4 <= 3? no; 4 < 4? no -> Rejected
    let (events, report) = run_script(
        10,
        &[4, 7, 7, 8, 5, 7, 6, 3, 4],
        20,
        &AcceptancePolicy::late_acceptance(history(2)),
    );

    let outcomes: Vec<Outcome> = events.iter().map(|event| decided(event).0).collect();
    assert_eq!(
        outcomes,
        vec![
            Outcome::NewBest,
            Outcome::AcceptedNonImproving,
            Outcome::AcceptedNonImproving,
            Outcome::Rejected,
            Outcome::ImprovedCurrent,
            Outcome::Rejected,
            Outcome::Rejected,
            Outcome::NewBest,
            Outcome::Rejected,
        ]
    );

    // The checkpoint law, on the accepted-worse iteration: current moved to
    // the worse candidate, best did not move.
    assert_eq!(
        decided(&events[1]),
        (Outcome::AcceptedNonImproving, score(7), score(7), score(4))
    );

    // Terminal state: the last new best is retained as best; the rejected
    // tail leaves current equal to it.
    assert_eq!(report.best.score(), score(3));
    assert_eq!(report.current.score(), score(3));
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
}

/// The law: on a saturated fitness array (every slot equal to the best
/// score) no worsening candidate can be accepted.
#[test]
fn saturated_history_is_greedy_like_forever() {
    let report = fixture_engine_configured(
        StepUp,
        0,
        6,
        5,
        StoppingRule::none(),
        AcceptancePolicy::late_acceptance(history(2)),
    )
    .run_to_terminal();

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    for event in report.recorder().events() {
        let LifecycleEvent::Transaction(transaction) = event else {
            continue;
        };
        let TransactionOutcome::Decided(_) = transaction.outcome else {
            continue;
        };
        assert_eq!(decided(transaction).0, Outcome::Rejected);
    }
}

/// Whether every decided event agrees with the sideways-accepting
/// hill-climbing rule: accepted exactly when the candidate is at least as
/// good as the pre-decision current score.
fn matches_sideways_hill_climbing(initial: Score, events: &[TransactionEvent<Countdown>]) -> bool {
    let mut current = initial;
    events.iter().all(|event| {
        let (outcome, candidate, post_current, _best) = decided(event);
        let accepted = outcome != Outcome::Rejected;
        let sideways_rule = candidate <= current;
        current = post_current;
        accepted == sideways_rule
    })
}

/// The law: a unit history degenerates to sideways-accepting hill climbing
/// — the fitness slot can never exceed the current score, so only the
/// sideways clause ever decides. The negative control replays the same
/// oracle against the history-length-two trajectory, where an
/// accepted-worse iteration must break it.
#[test]
fn unit_history_is_sideways_hill_climbing() {
    // it1: 5 <= 5 sideways-accepted; it2: 6 rejected both ways;
    // it3: 4 new best; it4: 5 rejected (slot already lowered to 4).
    let (events, _report) = run_script(
        5,
        &[5, 6, 4, 5],
        20,
        &AcceptancePolicy::late_acceptance(history(1)),
    );
    assert_eq!(events.len(), 4);
    assert!(matches_sideways_hill_climbing(score(5), &events));
    // Non-vacuity: the trajectory contains a genuine sideways acceptance.
    assert_eq!(decided(&events[0]).0, Outcome::AcceptedNonImproving);

    // Negative control: a longer history accepts worse candidates, which
    // the sideways rule must fail to explain.
    let (worse_events, _worse_report) = run_script(
        10,
        &[4, 7],
        20,
        &AcceptancePolicy::late_acceptance(history(2)),
    );
    assert!(!matches_sideways_hill_climbing(score(10), &worse_events));
}

/// The law: an accepted-worse iteration is not a new best, so it does not
/// reset the stagnation count — the run stagnates while late acceptance
/// keeps accepting.
#[test]
fn accepted_worse_does_not_reset_stagnation() {
    let report = fixture_engine_configured(
        Script::new([4, 7, 7, 7, 7]),
        10,
        20,
        9,
        StoppingRule::none()
            .with_stagnation(NonZeroU64::new(4).expect("law fixtures use nonzero bounds")),
        AcceptancePolicy::late_acceptance(history(4)),
    )
    .run_to_terminal();

    // Iteration 1 promotes a new best; iterations 2-5 are accepted without
    // promotion and the stagnation bound fires at exactly four.
    assert_eq!(
        report.cause,
        TerminalCause::Stagnated {
            since_best: 4,
            budget_remaining: 15
        }
    );
    assert_eq!(report.iterations, 5);
    let accepted_after_best = report
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => match transaction.outcome {
                TransactionOutcome::Decided(_) => Some(transaction.as_ref()),
                TransactionOutcome::Passed(_) | TransactionOutcome::Exhausted(_) => None,
            },
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .skip(1)
        .filter(|event| decided(event).0 == Outcome::AcceptedNonImproving)
        .count();
    assert_eq!(accepted_after_best, 4);
}

/// The law: a run under late acceptance replays identically across any
/// grant split — the fitness ring is engine state and survives pauses,
/// extending the existing greedy-only replay laws to a live ring.
#[test]
fn grant_splits_replay_identically_under_late_acceptance() {
    let build = || {
        fixture_engine_configured(
            RandomStep,
            9,
            30,
            23,
            StoppingRule::none(),
            AcceptancePolicy::late_acceptance(history(3)),
        )
    };
    let whole = build().run_to_terminal();
    let split = drive_with_grants(build(), std::iter::repeat(4));

    assert_eq!(whole.recorder().events(), split.recorder().events());
    assert_eq!(whole.cause, split.cause);
    assert_eq!(whole.iterations, split.iterations);
    assert_eq!(whole.rng, split.rng);
}

#[test]
fn public_acceptance_replay_matches_every_recorded_decision() {
    let policy = AcceptancePolicy::diversified_late_acceptance(history(3));
    let initial = score(10);
    let (events, report) = run_script(10, &[4, 7, 12, 7, 9, 3], 6, &policy);
    let mut replay = AcceptanceReplay::new(&policy, initial);

    for event in &events {
        let TransactionOutcome::Decided(decision) = &event.outcome else {
            continue;
        };
        assert_eq!(
            replay.observe(decision.candidate_score),
            decision.acceptance
        );
        assert_eq!(
            replay.current_score(),
            Countdown::evaluate(decision.current.key)
        );
        assert_eq!(replay.best_score(), decision.best_score);
    }
    assert_eq!(replay.current_score(), report.current.score());
    assert_eq!(replay.best_score(), report.best.score());
}

/// Fig. 1 of Namazi et al. 2018, simulated naively: the reference the
/// engine's late acceptance is universally compared against.
fn reference_outcomes(initial: u32, length: usize, candidates: &[u32]) -> Vec<Outcome> {
    let mut ring = vec![initial; length];
    let mut current = initial;
    let mut best = initial;
    let mut slot = 0_usize;
    let mut outcomes = Vec::new();
    for candidate in candidates.iter().copied() {
        let accepted = candidate <= current || candidate < ring[slot];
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
        if current < ring[slot] {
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
    /// trajectories and history lengths, the engine's outcome sequence
    /// equals the naive Fig. 1 reference - the hand-computed KATs,
    /// generalized.
    #[test]
    fn late_acceptance_agrees_with_the_reference(
        initial in 0_u32..30,
        length in 1_usize..8,
        candidates in proptest::collection::vec(0_u32..30, 0..40),
    ) {
        let (events, _report) = run_script(
            initial,
            &candidates,
            u64::try_from(candidates.len()).expect("trajectory lengths fit in u64") + 1,
            &AcceptancePolicy::late_acceptance(history(length)),
        );
        let observed: Vec<Outcome> = events.iter().map(|event| decided(event).0).collect();
        proptest::prop_assert_eq!(
            observed,
            reference_outcomes(initial, length, &candidates)
        );
    }
}
