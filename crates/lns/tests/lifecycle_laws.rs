// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Lifecycle laws for the engine, proven as readable known-answer examples.
//!
//! Each law is paired with a negative control where the green would otherwise
//! be free. The same laws, universally quantified over seeds, budgets, and
//! grant partitions, live in `lifecycle_properties.rs`; the shared fixture is
//! in `support/`.

mod support;

use constraint_solver_lns::{
    AcceptanceOutcome as Outcome, Advance, FeasibilityFirstScore, LifecycleEvent, NoQuality,
    TerminalCause, TransactionEvent, TransactionOutcome,
};

use support::{
    Countdown, ExhaustAlways, PassAlways, PassNTimesThenExhaust, ProposeCurrent, RandomStep,
    StepDown, StepUp, fixture_engine, grant, run_with_grants,
};

fn transactions<'events>(
    events: &'events [LifecycleEvent<&'static str, Countdown>],
) -> Vec<&'events TransactionEvent<Countdown>> {
    events
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect()
}

#[test]
fn budget_exhaustion_consumes_exactly_the_budget() {
    let report = fixture_engine(StepUp, 10, 7, 1).run_to_terminal();
    let events = transactions(report.recorder().events());

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 7);
    assert_eq!(events.len(), 7);
    let ordinals: Vec<u64> = events.iter().map(|event| event.transaction.get()).collect();
    assert_eq!(ordinals, vec![0, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn a_grant_strictly_larger_than_the_budget_terminates_and_never_pauses() {
    // Grants are scheduling quanta, not entitlements: a driver may offer
    // more work than the budget has left, and the run still terminates at
    // the budget with nothing owed. Budget exhaustion wins over grant
    // exhaustion, so the oversized grant must yield a terminal, not a
    // pause with a drained budget.
    let engine = fixture_engine(StepUp, 10, 5, 1);
    match engine.advance(grant(50)) {
        Advance::Terminal(report) => {
            assert_eq!(report.cause, TerminalCause::BudgetExhausted);
            assert_eq!(report.iterations, 5);
        }
        Advance::Paused(paused) => panic!(
            "a grant covering the whole remaining budget must terminate; \
             paused with {} budget remaining",
            paused.budget_remaining(),
        ),
    }
}

#[test]
fn greedy_rejects_every_non_improving_candidate() {
    let report = fixture_engine(StepUp, 10, 5, 1).run_to_terminal();
    let events = transactions(report.recorder().events());

    assert!(
        events
            .iter()
            .all(|event| matches!(&event.outcome, TransactionOutcome::Decided(decided) if decided.acceptance == Outcome::Rejected)),
        "a strictly-worse candidate must always be rejected under greedy acceptance",
    );
    assert_eq!(*report.current.state(), 10, "current must be unchanged");
    assert_eq!(*report.best.state(), 10, "best-so-far must be unchanged");
}

#[test]
fn improving_candidates_promote_best_and_current_together() {
    let report = fixture_engine(StepDown, 3, 10, 1).run_to_terminal();
    let events = transactions(report.recorder().events());

    // Every improvement over current is also an improvement over the best so
    // far here, so every completed iteration is a NewBest.
    assert!(
        events
            .iter()
            .filter_map(|event| match &event.outcome {
                TransactionOutcome::Decided(decided) => Some(decided),
                TransactionOutcome::Passed(_) | TransactionOutcome::Exhausted(_) => None,
            })
            .all(|decided| decided.acceptance == Outcome::NewBest),
        "each strict improvement from the seed state must be a NewBest",
    );
    assert!(
        events
            .iter()
            .filter_map(|event| match &event.outcome {
                TransactionOutcome::Decided(decided) => Some(decided),
                TransactionOutcome::Passed(_) | TransactionOutcome::Exhausted(_) => None,
            })
            .all(|decided| decided.best_score == Countdown::evaluate(decided.current.key)),
        "under greedy descent best and current move together",
    );
    assert_eq!(*report.best.state(), 0);
    assert!(report.best.score().is_feasible());
}

#[test]
fn producer_unavailability_is_charged_until_budget_exhaustion() {
    let report = fixture_engine(StepDown, 3, 10, 1).run_to_terminal();

    // Three improving iterations reach the floor. Later unavailable phases
    // remain exact visible passes; they do not author a terminal.
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 10);
}

#[test]
fn immediate_unavailability_is_visible_and_charged() {
    let report = fixture_engine(ExhaustAlways, 5, 9, 1).run_to_terminal();

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 9);
    assert_eq!(
        transactions(report.recorder().events()).len(),
        9,
        "every unavailable selection is visible and charged"
    );
}

#[test]
fn passing_forever_burns_the_budget_in_plain_sight() {
    // A pass is a charged iteration with no candidate: an operator that
    // passes forever cannot stall the engine invisibly — it consumes the
    // whole budget, one visible passed event at a time, and the run ends in
    // ordinary budget exhaustion with the seed state untouched.
    let report = fixture_engine(PassAlways, 5, 6, 1).run_to_terminal();
    let events = transactions(report.recorder().events());

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 6);
    assert_eq!(events.len(), 6, "every pass must be charged and emitted");
    assert!(
        events
            .iter()
            .all(|event| matches!(event.outcome, TransactionOutcome::Passed(_)))
    );
    let ordinals: Vec<u64> = events.iter().map(|event| event.transaction.get()).collect();
    assert_eq!(
        ordinals,
        vec![0, 1, 2, 3, 4, 5],
        "pass ordinals must be dense, not constant or repeated",
    );
    assert_eq!(*report.best.state(), 5, "a pass changes nothing");
    assert_eq!(*report.current.state(), 5);
}

#[test]
fn failed_and_unavailable_phases_are_both_visible_charged_passes() {
    // Their receipt evidence remains distinct, but neither producer outcome
    // has authority to end the engine run.
    let passing = fixture_engine(PassAlways, 5, 6, 1).run_to_terminal();
    let exhausted = fixture_engine(ExhaustAlways, 5, 6, 1).run_to_terminal();

    assert_eq!(passing.cause, TerminalCause::BudgetExhausted);
    assert_eq!(passing.iterations, 6);
    assert_eq!(exhausted.cause, TerminalCause::BudgetExhausted);
    assert_eq!(exhausted.iterations, 6);
}

#[test]
fn each_pass_consumes_exactly_one_grant_installment() {
    // Grant accounting for passes, pinned per installment: three reviewers
    // (two in-process, one cross-model) independently found that no law
    // would go red if a pass stopped decrementing the grant — every other
    // pass law runs through run_to_terminal, where the budget guard masks
    // grant arithmetic. Three one-iteration grants against a passing
    // proposer must pause twice and terminate once, in that order.
    let engine = fixture_engine(PassAlways, 5, 3, 1);

    let Advance::Paused(after_one) = engine.advance(grant(1)) else {
        panic!("one pass against budget 3 must pause, not terminate");
    };
    assert_eq!(after_one.iterations(), 1);
    assert_eq!(after_one.budget_remaining(), 2);

    let Advance::Paused(after_two) = after_one.advance(grant(1)) else {
        panic!("two passes against budget 3 must pause, not terminate");
    };
    assert_eq!(after_two.iterations(), 2);
    assert_eq!(after_two.budget_remaining(), 1);

    let Advance::Terminal(report) = after_two.advance(grant(1)) else {
        panic!("the third pass exhausts the budget and must terminate");
    };
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 3);
    assert_eq!(transactions(report.recorder().events()).len(), 3);
}

#[test]
fn unavailability_after_failures_remains_visible_until_budget_exhaustion() {
    // The mixed trajectory retains the first three executed failures and all
    // later unavailable-phase receipts as charged passes.
    let report = fixture_engine(PassNTimesThenExhaust::new(3), 5, 10, 1).run_to_terminal();
    let events = transactions(report.recorder().events());

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 10);
    assert_eq!(events.len(), 10);
    assert!(
        events[..3]
            .iter()
            .all(|event| matches!(event.outcome, TransactionOutcome::Passed(_)))
    );
    assert!(
        events[3..]
            .iter()
            .all(|event| matches!(event.outcome, TransactionOutcome::Passed(_)))
    );
}

#[test]
fn a_candidate_equal_to_current_is_a_charged_rejected_no_op() {
    // The contract explicitly permits proposing the current state back
    // (fall-back-to-original repairs depend on it): the engine charges the
    // iteration, decides Rejected, and changes nothing.
    let report = fixture_engine(ProposeCurrent, 4, 3, 1).run_to_terminal();
    let events = transactions(report.recorder().events());

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 3);
    assert_eq!(events.len(), 3);
    for event in &events {
        assert!(
            matches!(&event.outcome, TransactionOutcome::Decided(decided) if decided.acceptance == Outcome::Rejected)
        );
    }
    assert_eq!(*report.current.state(), 4, "a no-op must change nothing");
    assert_eq!(*report.best.state(), 4);
}

#[test]
fn best_never_worsens_and_always_bounds_current() {
    let report = fixture_engine(RandomStep, 8, 64, 7).run_to_terminal();
    let events = transactions(report.recorder().events());

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    let mut previous_best: Option<FeasibilityFirstScore<NoQuality>> = None;
    for event in &events {
        let TransactionOutcome::Decided(decided) = &event.outcome else {
            panic!("RandomStep always produces a candidate");
        };
        let current = Countdown::evaluate(decided.current.key);
        assert!(
            decided.best_score <= current,
            "the best so far must bound current at every event",
        );
        assert!(
            decided.best_score <= decided.candidate_score,
            "the best so far must bound every candidate after promotion",
        );
        if let Some(previous) = previous_best {
            assert!(
                decided.best_score <= previous,
                "the best so far must never worsen"
            );
        }
        previous_best = Some(decided.best_score);
    }
}

#[test]
fn grant_split_run_is_identical_to_its_single_grant_equivalent() {
    let (single_events, single_report) = run_with_grants(RandomStep, 8, 8, &[8], 42);
    let (split_events, split_report) = run_with_grants(RandomStep, 8, 8, &[3, 3, 2], 42);

    assert_eq!(single_events, split_events);
    assert_eq!(single_report.cause, split_report.cause);
    assert_eq!(single_report.iterations, split_report.iterations);
    assert_eq!(single_report.best.score(), split_report.best.score());
    assert_eq!(single_report.current.score(), split_report.current.score());
    assert_eq!(single_report.rng, split_report.rng);
}

#[test]
fn grant_split_replay_negative_control_different_seeds_diverge() {
    // The replay law above is worthless if the comparison would pass for any
    // two runs. Different seeds must produce different event projections.
    let (events_a, _) = run_with_grants(RandomStep, 8, 8, &[8], 1);
    let (events_b, _) = run_with_grants(RandomStep, 8, 8, &[8], 2);
    assert_ne!(
        events_a, events_b,
        "the event projection must be sensitive to the seed, or the \
         grant-split replay law compares nothing",
    );
}

#[test]
fn pause_leaves_the_engine_resumable_with_remaining_budget() {
    let engine = fixture_engine(StepUp, 10, 5, 1);
    match engine.advance(grant(2)) {
        Advance::Paused(paused) => {
            assert_eq!(paused.iterations(), 2);
            assert_eq!(paused.budget_remaining(), 3);
        }
        Advance::Terminal(_report) => {
            panic!("a grant smaller than the budget must pause");
        }
    }
}

#[test]
fn finish_converts_abandonment_into_a_typed_terminal() {
    let engine = fixture_engine(StepUp, 10, 5, 1);
    match engine.advance(grant(2)) {
        Advance::Paused(paused) => {
            let report = paused.finish();
            assert_eq!(
                report.cause,
                TerminalCause::Abandoned {
                    budget_remaining: 3
                },
            );
            assert_eq!(report.iterations, 2);
        }
        Advance::Terminal(_report) => {
            panic!("a grant smaller than the budget must pause");
        }
    }
}

#[test]
fn budget_exhaustion_wins_over_grant_exhaustion() {
    // Grant and budget run out on the same iteration boundary: the run is
    // terminal, never paused with zero budget.
    let (events, report) = run_with_grants(StepUp, 10, 4, &[4], 3);
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(transactions(&events).len(), 4);
}

#[test]
fn identical_runs_are_deterministic() {
    let (events_a, report_a) = run_with_grants(RandomStep, 8, 16, &[16], 42);
    let (events_b, report_b) = run_with_grants(RandomStep, 8, 16, &[16], 42);
    assert_eq!(events_a, events_b);
    assert_eq!(report_a.rng, report_b.rng);
    assert_eq!(report_a.best.score(), report_b.best.score());
}
