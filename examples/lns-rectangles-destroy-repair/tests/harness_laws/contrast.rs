// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Structural law for the naive/fallback repair contrast pair.

use constraint_solver_example_lns_rectangles_destroy_repair::{
    RelocateWithFallback, solve, solve_with, tight_instance,
};
use constraint_solver_example_lns_rectangles_hill_climbing::RectangleArrangement;
use constraint_solver_lns::{
    AcceptanceOutcome, LifecycleEvent, RandomK, RecordingRecorder, TransactionEvent,
    TransactionOutcome,
};

use super::{budget, destroy, rng};

fn transactions<Configuration>(
    events: &[LifecycleEvent<Configuration, RectangleArrangement>],
) -> Vec<&TransactionEvent<RectangleArrangement>> {
    events
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect()
}

fn assert_same_structural_step(
    naive_event: &TransactionEvent<RectangleArrangement>,
    fallback_event: &TransactionEvent<RectangleArrangement>,
) {
    assert_eq!(
        naive_event.transaction, fallback_event.transaction,
        "contrast steps must carry the same transaction occurrence",
    );
    assert_eq!(
        naive_event.started_from.key, fallback_event.started_from.key,
        "contrast steps must start from the same structural state",
    );
    let expected_shape = matches!(
        (&naive_event.outcome, &fallback_event.outcome),
        (
            TransactionOutcome::Passed(_) | TransactionOutcome::Decided(_),
            TransactionOutcome::Decided(_),
        )
    );
    assert!(
        expected_shape,
        "unexpected contrast outcomes: {:?} vs {:?}",
        naive_event.outcome, fallback_event.outcome,
    );
    match (&naive_event.outcome, &fallback_event.outcome) {
        (TransactionOutcome::Passed(_), TransactionOutcome::Decided(decision)) => {
            assert_eq!(
                decision.acceptance,
                AcceptanceOutcome::Rejected,
                "a fallback no-op must be rejected",
            );
            assert_eq!(
                decision.current.key, naive_event.started_from.key,
                "a naive pass must align with a fallback rejected no-op",
            );
            assert_eq!(
                decision.candidate_state.key, decision.current.key,
                "the fallback candidate must be the unchanged structural state",
            );
        }
        (
            TransactionOutcome::Decided(naive_decision),
            TransactionOutcome::Decided(fallback_decision),
        ) => {
            assert_eq!(
                naive_decision.iteration, fallback_decision.iteration,
                "contrast decisions must share an iteration"
            );
            assert_eq!(
                naive_decision.attempted(),
                fallback_decision.attempted(),
                "contrast decisions must attempt the same action and candidate"
            );
            assert_eq!(
                naive_decision.acceptance, fallback_decision.acceptance,
                "contrast decisions must make the same acceptance choice"
            );
            assert_eq!(
                naive_decision.candidate_state.key, fallback_decision.candidate_state.key,
                "contrast candidates must have the same structural state"
            );
            assert_eq!(
                naive_decision.candidate_score, fallback_decision.candidate_score,
                "contrast candidates must have the same score"
            );
            assert_eq!(
                naive_decision.current.key, fallback_decision.current.key,
                "contrast decisions must leave the same current state"
            );
            assert_eq!(
                naive_decision.best_score, fallback_decision.best_score,
                "contrast decisions must leave the same best score"
            );
        }
        (TransactionOutcome::Passed(_) | TransactionOutcome::Exhausted(_), _)
        | (
            TransactionOutcome::Decided(_),
            TransactionOutcome::Passed(_) | TransactionOutcome::Exhausted(_),
        ) => {}
    }
}

#[test]
fn contrast_pair_diverges_only_in_what_the_events_reveal() {
    // Same seed, budget, and tight instance: the naive arm passes on stuck
    // placements while the fallback arm materializes rejected no-ops. The
    // pass count keeps this contrast non-vacuous.
    for seed in [1_u64, 6, 11] {
        let naive = solve(
            tight_instance(),
            destroy(2),
            &rng(seed),
            budget(400),
            RecordingRecorder::default(),
        );
        let naive_events = transactions(naive.recorder().events());
        let naive_passes = naive_events
            .iter()
            .filter(|event| matches!(event.outcome, TransactionOutcome::Passed(_)))
            .count();

        let fallback = solve_with(
            RelocateWithFallback::new(RandomK),
            tight_instance(),
            destroy(2),
            &rng(seed),
            budget(400),
            RecordingRecorder::default(),
        );
        let fallback_events = transactions(fallback.recorder().events());

        assert!(
            naive_passes > 0,
            "seed {seed}: the tight instance must make the naive arm pass",
        );
        assert!(
            fallback_events
                .iter()
                .all(|event| !matches!(event.outcome, TransactionOutcome::Passed(_))),
            "seed {seed}: the fallback arm must never pass",
        );
        assert_eq!(naive_events.len(), fallback_events.len());
        for (naive_event, fallback_event) in naive_events.iter().zip(&fallback_events) {
            assert_same_structural_step(naive_event, fallback_event);
        }

        assert_eq!(naive.cause, fallback.cause);
        assert_eq!(naive.iterations, fallback.iterations);
        assert_eq!(
            naive.best.score(),
            fallback.best.score(),
            "seed {seed}: relabeling must tie the final score",
        );
        assert_eq!(
            naive.rng, fallback.rng,
            "seed {seed}: both arms must end at the same stream position",
        );
    }
}
