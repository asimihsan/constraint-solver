// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the LNS layer, proven as readable known-answer examples.
//!
//! Three claims: the scheduled destroy size actually reaches the repair; a
//! failing repair is charged without inventing a producer-owned terminal; and
//! the RNG handed to a repair is the engine's deterministic stream, so
//! identical seeds replay identically.

#![allow(
    clippy::expect_used,
    clippy::unwrap_in_result,
    reason = "law-test scaffolding fails loudly when it is itself invalid; \
              a `?` returning early would silently turn a broken fixture \
              into a plausible repair failure"
)]

mod support;

use constraint_solver_lns::{
    AcceptanceOutcome, AcceptancePolicy, CountedWork, DestroySchedule, DestroySize,
    DeterministicRng, Engine, EvaluatedState, LifecycleEvent, LnsProposer, Observers, PhaseFailure,
    PhaseFailureCode, RecordingRecorder, Repair, RepairContext, RepairResult, RepairSelection,
    ReproducibleRng as _, RunSequence, SelectionContext, StoppingRule, TerminalCause,
    TransactionOutcome,
};

use support::{
    Countdown, CountdownAction, budget, countdown_candidate_result, destroy_size,
    phase_work_budget, select_countdown_action,
};

macro_rules! countdown_select {
    () => {
        fn select<'menu>(
            &self,
            context: SelectionContext<'menu, '_, Countdown>,
            _workspace: &mut Self::Workspace,
        ) -> RepairSelection<'menu, Countdown>
        where
            CountdownAction: 'menu,
        {
            let SelectionContext {
                destroy, actions, ..
            } = context;
            select_countdown_action(destroy, actions)
        }
    };
}

fn counter_after_destroying(current: &EvaluatedState<Countdown>, destroy: DestroySize) -> u32 {
    let step = u32::try_from(destroy.get()).expect("test destroy sizes fit in the counter");
    current.state().saturating_sub(step)
}

/// Repairs by stepping the counter down by exactly the destroy size, so the
/// trajectory itself proves which size the repair received.
struct StepDownByDestroy;

impl Repair<Countdown> for StepDownByDestroy {
    type Workspace = ();

    fn new_workspace(&self) -> Self::Workspace {}

    countdown_select!();

    fn repair(
        &self,
        context: RepairContext<'_, Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairResult<Countdown> {
        let RepairContext {
            current,
            destroy,
            requested,
            ..
        } = context;
        let next = counter_after_destroying(current, destroy);
        countdown_candidate_result(requested, *current.state(), next)
    }
}

/// Steps down by the destroy size until a declared floor, then fails visibly.
///
/// Pure and state-derived: the floor is this operator's declared
/// neighborhood boundary. Reaching it remains a charged producer failure;
/// only the engine owns the run terminal (a cross-model review replaced the
/// earlier `Cell`-based fixture because mutable hidden state would not prove
/// this boundary).
struct StepDownUntilFloor {
    floor: u32,
}

impl Repair<Countdown> for StepDownUntilFloor {
    type Workspace = ();

    fn new_workspace(&self) -> Self::Workspace {}

    countdown_select!();

    fn repair(
        &self,
        context: RepairContext<'_, Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairResult<Countdown> {
        let RepairContext {
            current,
            destroy,
            requested,
            ..
        } = context;
        if *current.state() <= self.floor {
            return RepairResult::RealizationFailed {
                used: CountedWork(1),
                failure: PhaseFailure::new(
                    PhaseFailureCode::ProducerRejected,
                    u64::from(self.floor),
                ),
            };
        }
        let next = counter_after_destroying(current, destroy);
        countdown_candidate_result(requested, *current.state(), next)
    }
}

/// Steps down by a random amount in `0..=destroy`, consuming RNG draws so
/// replay claims are non-vacuous.
struct RandomPartialRepair;

impl Repair<Countdown> for RandomPartialRepair {
    type Workspace = ();

    fn new_workspace(&self) -> Self::Workspace {}

    countdown_select!();

    fn repair(
        &self,
        context: RepairContext<'_, Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairResult<Countdown> {
        let RepairContext {
            current,
            destroy,
            requested,
            rng,
            ..
        } = context;
        let bound = u64::try_from(destroy.get()).expect("test destroy sizes fit in u64");
        let drawn = rng
            .choose_u64_below(bound + 1)
            .expect("bound + 1 is non-zero");
        let step = u32::try_from(drawn).expect("drawn step fits in the counter");
        let next = current.state().saturating_sub(step);
        countdown_candidate_result(requested, *current.state(), next)
    }
}

fn run_repair<R: Repair<Countdown>>(
    repair: R,
    destroy: DestroySize,
    initial: u32,
    iterations: u64,
    seed: u64,
) -> constraint_solver_lns::TerminalResult<
    &'static str,
    Countdown,
    DestroySchedule,
    RecordingRecorder<&'static str, Countdown>,
> {
    let workspace = repair.new_workspace();
    let proposer = LnsProposer::new(repair, workspace);
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run("LNS law"))
        .problem(Countdown)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(destroy),
            RecordingRecorder::default(),
        ))
        .initial(initial)
        .budget(budget(iterations))
        .phase_work_budget(phase_work_budget(initial, iterations))
        .rng(DeterministicRng::new(seed))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal()
}

#[test]
fn scheduled_destroy_size_reaches_the_repair() {
    let report = run_repair(StepDownByDestroy, destroy_size(2), 7, 4, 1);

    // 7 -> 5 -> 3 -> 1 -> 0 (the last step saturates at the floor). A
    // proposer that dropped or altered the size — for example always
    // destroying one element — would end at 3 instead, so this exact
    // trajectory is the pass-through proof.
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(*report.best.state(), 0);
    assert_eq!(*report.current.state(), 0);
    assert!(
        report
            .recorder()
            .events()
            .iter()
            .filter_map(|event| match event {
                LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
                LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
            })
            .all(|event| matches!(&event.outcome, TransactionOutcome::Decided(decided) if decided.acceptance == AcceptanceOutcome::NewBest)),
        "every fixed-size step from 7 strictly improves"
    );
}

#[test]
fn repair_failure_is_charged_without_a_new_terminal_kind() {
    let report = run_repair(
        StepDownUntilFloor { floor: 97 },
        destroy_size(1),
        100,
        10,
        1,
    );

    // Three candidates reach the floor; every later realization failure is
    // charged as a visible pass, and the ordinary budget terminal closes the
    // run. No producer-authored exhaustion terminal survives the cutover.
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 10);
    assert_eq!(*report.current.state(), 97);
}

/// Reports an executed realization failure on every draw.
struct PassingRepair;

impl Repair<Countdown> for PassingRepair {
    type Workspace = ();

    fn new_workspace(&self) -> Self::Workspace {}

    countdown_select!();

    fn repair(
        &self,
        _context: RepairContext<'_, Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairResult<Countdown> {
        RepairResult::RealizationFailed {
            used: CountedWork(1),
            failure: PhaseFailure::new(PhaseFailureCode::ProducerRejected, 0),
        }
    }
}

#[test]
fn a_passing_repair_is_charged_not_terminal() {
    // The adapter must retain each executed failure and charge the iteration;
    // producer failure cannot impersonate an engine-owned terminal. The exact
    // iteration count and terminal pin that mapping.
    let report = run_repair(PassingRepair, destroy_size(2), 9, 4, 1);
    let events: Vec<_> = report
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect();

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 4);
    assert_eq!(events.len(), 4);
    assert!(
        events
            .iter()
            .all(|event| matches!(event.outcome, TransactionOutcome::Passed(_)))
    );
    assert_eq!(*report.best.state(), 9);
}

#[test]
fn repairs_draw_from_the_engine_stream_and_replay_identically() {
    let run = |seed: u64| run_repair(RandomPartialRepair, destroy_size(3), 50, 20, seed);

    let report_a = run(11);
    let report_b = run(11);
    assert_eq!(
        report_a.recorder().events(),
        report_b.recorder().events(),
        "identical seeds replay identically"
    );
    assert_eq!(*report_a.best.state(), *report_b.best.state());
    assert_eq!(report_a.rng.draws, report_b.rng.draws);
    assert!(
        report_a.rng.draws > 0,
        "the repair must actually consume engine RNG draws, \
         or the replay claim above is vacuous"
    );

    // Negative control: a different seed produces a different trajectory
    // (verified at authoring time for these pinned seeds).
    let report_c = run(12);
    assert_ne!(
        report_a.recorder().events(),
        report_c.recorder().events(),
        "seed must influence the trajectory"
    );
}
