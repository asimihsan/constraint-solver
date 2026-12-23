// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Laws of the reactive destroy schedule and its engine-owned policy seam.
//!
//! The seam law first: the engine-owned policy reaches exactly the state
//! obtained by replaying the complete engine-owned lifecycle stream. Then the
//! schedule's own laws: a degenerate reactive schedule is bit-identical to a
//! fixed one (the boundary law), and the growth rule's staircase is pinned by
//! hand-computed known answers — growth exactly at the stall bound, executed
//! failures and accepted-but-not-best iterations advancing the stall count,
//! deliberate passes and unavailable roots leaving it unchanged, the ceiling
//! holding, and a control run that never stalls never growing.
//!
//! Every staircase is asserted as the exact per-iteration size sequence
//! the repair received, so an off-by-one in the stall bound, a reset on
//! the wrong outcome, or a skipped pass each produce a different
//! sequence and go red here.

#![allow(
    clippy::expect_used,
    reason = "law-test scaffolding fails loudly when it is itself invalid"
)]

mod support;

use std::cell::RefCell;
use std::num::{NonZeroU64, NonZeroUsize};
use std::rc::Rc;

use constraint_solver_lns::{
    AcceptancePolicy, CountedWork, DestroySchedule, LnsProposer, PhaseFailure, PhaseFailureCode,
    PolicyState as _, ReactiveDestroy, Repair, RepairContext, RepairResult, RepairSelection,
    SelectionContext, StoppingRule, TerminalCause,
};

use support::{Countdown, countdown_candidate_result, destroy_size, select_countdown_action};

fn reactive(initial: usize, ceiling: usize, grow_after: u64) -> DestroySchedule {
    DestroySchedule::reactive(ReactiveDestroy {
        initial: destroy_size(initial),
        ceiling: destroy_size(ceiling),
        grow_after: NonZeroU64::new(grow_after).expect("test stall bounds are non-zero"),
    })
}

/// What one scripted repair call should do to the countdown state.
#[derive(Clone, Copy)]
enum Move {
    /// Propose a strictly better state (one below current).
    Improve,
    /// Propose the current state itself (a sideways candidate).
    Sideways,
    /// Propose a strictly worse state (one above current).
    Worsen,
    /// Decline this draw as a charged pass.
    Pass,
    /// Deliberately stop realization after charged work.
    DeliberatePass,
    /// Stop before realization can begin.
    Unavailable,
}

/// Replays a scripted move sequence while recording the destroy size the
/// engine handed to every call — the staircase KATs' measuring
/// instrument. Test-local statefulness (single-run KATs), like the
/// lifecycle laws' `Script`.
struct ScriptedRecordingRepair {
    moves: RefCell<std::collections::VecDeque<Move>>,
    sizes: Rc<RefCell<Vec<usize>>>,
}

impl ScriptedRecordingRepair {
    fn new(moves: impl IntoIterator<Item = Move>) -> (Self, Rc<RefCell<Vec<usize>>>) {
        let sizes = Rc::new(RefCell::new(Vec::new()));
        let repair = Self {
            moves: RefCell::new(moves.into_iter().collect()),
            sizes: Rc::clone(&sizes),
        };
        (repair, sizes)
    }
}

impl Repair<Countdown> for ScriptedRecordingRepair {
    type Workspace = ();

    fn new_workspace(&self) -> Self::Workspace {}

    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, Countdown>,
        _workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, Countdown>
    where
        support::CountdownAction: 'menu,
    {
        let SelectionContext {
            destroy, actions, ..
        } = context;
        select_countdown_action(destroy, actions)
    }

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
        self.sizes.borrow_mut().push(destroy.get());
        let step = self
            .moves
            .borrow_mut()
            .pop_front()
            .expect("the scripted move sequence must cover the whole budget");
        match step {
            Move::Improve => {
                let next = current
                    .state()
                    .checked_sub(1)
                    .expect("scripted improvements start high enough to step down");
                countdown_candidate_result(requested, *current.state(), next)
            }
            Move::Sideways => {
                countdown_candidate_result(requested, *current.state(), *current.state())
            }
            Move::Worsen => {
                let next = current.state().saturating_add(1);
                countdown_candidate_result(requested, *current.state(), next)
            }
            Move::Pass => RepairResult::RealizationFailed {
                used: CountedWork(1),
                failure: PhaseFailure::new(PhaseFailureCode::ProducerRejected, 0),
            },
            Move::DeliberatePass => RepairResult::RealizationPassed {
                used: CountedWork(1),
            },
            Move::Unavailable => RepairResult::RealizationUnavailable {
                cause: constraint_solver_lns::CountedPrecondition(0),
            },
        }
    }
}

#[test]
fn unavailable_and_deliberate_passes_do_not_inflate_reactive_destroy_size() {
    let sizes = sizes_of_run(
        &[
            Move::Unavailable,
            Move::DeliberatePass,
            Move::Unavailable,
            Move::DeliberatePass,
        ],
        reactive(2, 5, 1),
        AcceptancePolicy::greedy(),
    );
    assert_eq!(sizes, [2, 2, 2, 2]);
}

/// Runs a scripted repair under a reactive schedule to budget exhaustion
/// and returns the per-iteration destroy sizes the repair received.
fn sizes_of_run(
    moves: &[Move],
    schedule: DestroySchedule,
    acceptance: AcceptancePolicy,
) -> Vec<usize> {
    let (repair, sizes) = ScriptedRecordingRepair::new(moves.iter().copied());
    let iterations = u64::try_from(moves.len()).expect("script lengths fit the budget");
    let report = support::fixture_engine_configured(
        (LnsProposer::new(repair, ()), schedule),
        100,
        iterations,
        7,
        StoppingRule::none(),
        acceptance,
    )
    .run_to_terminal();
    assert_eq!(
        report.cause,
        TerminalCause::BudgetExhausted,
        "staircase runs must spend their whole scripted budget",
    );
    Rc::try_unwrap(sizes)
        .expect("the engine has dropped its recorder handle")
        .into_inner()
}

/// The seam law: engine-owned policy evolution equals independent replay of
/// the complete engine-owned event stream, including passes.
#[test]
fn engine_owned_policy_matches_replay_of_engine_owned_events() {
    let initial = reactive(1, 5, 3);
    let (repair, _sizes) = ScriptedRecordingRepair::new([
        Move::Worsen,
        Move::Pass,
        Move::Worsen,
        Move::Improve,
        Move::Sideways,
    ]);
    let report = support::fixture_engine_configured(
        (LnsProposer::new(repair, ()), initial.clone()),
        30,
        5,
        5,
        StoppingRule::none(),
        AcceptancePolicy::late_acceptance(NonZeroUsize::new(1).expect("unit history is non-zero")),
    )
    .run_to_terminal();
    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    let policy = report.observers.policy().clone();
    let mut replayed = initial;
    for event in report.recorder().events() {
        replayed.observe(event);
    }
    assert_eq!(policy, replayed);
    assert!(
        report
            .recorder()
            .events()
            .iter()
            .any(|event| matches!(event, constraint_solver_lns::LifecycleEvent::Transaction(
                transaction
            ) if matches!(transaction.outcome, constraint_solver_lns::TransactionOutcome::Passed(_)))),
        "the replay must include a charged pass"
    );
}

/// The boundary law: a reactive schedule whose ceiling equals its
/// initial size has nowhere to grow, so it replays a fixed schedule of
/// that size bit-identically — same events, same trajectory, same RNG
/// evidence. The reactive machinery is provably inert at its degenerate
/// point.
#[test]
fn a_reactive_schedule_pinned_to_its_initial_size_is_fixed() {
    let run = |schedule: DestroySchedule| {
        let report = support::fixture_engine(
            (LnsProposer::new(support::BurnThenFailRepair, ()), schedule),
            50,
            30,
            11,
        )
        .run_to_terminal();
        (report.recorder().events().to_vec(), report)
    };

    let (fixed_events, fixed_report) = run(DestroySchedule::fixed(destroy_size(3)));
    let (reactive_events, reactive_report) = run(reactive(3, 3, 1));

    assert_eq!(reactive_events, fixed_events);
    assert_eq!(reactive_report.cause, fixed_report.cause);
    assert_eq!(reactive_report.iterations, fixed_report.iterations);
    assert_eq!(reactive_report.best.state(), fixed_report.best.state());
    assert_eq!(reactive_report.rng, fixed_report.rng);
}

/// The growth staircase, hand-computed: every iteration is rejected, so
/// the stall count rises by one per iteration and the size steps up by
/// one element exactly when it reaches the stall bound — then the
/// ceiling holds. The exact sequence kills the near mutants: growing one
/// iteration early or late, or a ceiling that fails to cap, each
/// produce a different staircase.
#[test]
fn stalling_grows_the_destroy_size_at_the_stall_bound_until_the_ceiling() {
    let sizes = sizes_of_run(
        &[Move::Worsen; 10],
        reactive(2, 4, 3),
        AcceptancePolicy::greedy(),
    );
    // Start at 2; the third consecutive stall grows each step; 4 is the
    // ceiling and the tenth iteration would otherwise reach 5.
    assert_eq!(sizes, [2, 2, 2, 3, 3, 3, 4, 4, 4, 4]);
}

/// A charged pass is a failed repair — exactly the failure the growth
/// rule exists for — so passes advance the stall count like any other
/// charged iteration without a new best. A seam or schedule that
/// ignored passes would hold this staircase flat at 1.
#[test]
fn charged_passes_advance_the_stall_count() {
    let sizes = sizes_of_run(
        &[Move::Pass; 6],
        reactive(1, 3, 2),
        AcceptancePolicy::greedy(),
    );
    assert_eq!(sizes, [1, 1, 2, 2, 3, 3]);
}

/// Only a new best resets the schedule: under late acceptance a
/// sideways candidate is accepted without improving the best, and that
/// acceptance must not read as success — the stall count keeps rising
/// and the size keeps growing. A schedule that reset on any acceptance
/// would hold this staircase flat at 1.
#[test]
fn accepted_non_improving_iterations_do_not_reset_the_schedule() {
    let sizes = sizes_of_run(
        &[Move::Sideways; 6],
        reactive(1, 3, 2),
        AcceptancePolicy::late_acceptance(NonZeroUsize::new(1).expect("unit history is non-zero")),
    );
    assert_eq!(sizes, [1, 1, 2, 2, 3, 3]);
}

/// A new best resets the size to its initial value and the stall count
/// to zero — the "come home on success" half of the rule, interleaved
/// with growth so the reset is visibly a reset and not a cap.
///
/// Both scripted new bests land at a NONZERO stall count (one and two):
/// a reset that restored the size but kept the stall count would reach
/// the stall bound one iteration early after the second new best and
/// produce a different sequence, so the stall-count half of the reset
/// is observable here — a script whose new bests all arrive at a zero
/// stall count (the original spelling) could not see it.
#[test]
fn a_new_best_resets_the_size_and_the_stall_count() {
    let sizes = sizes_of_run(
        &[
            Move::Worsen,
            Move::Worsen,
            Move::Worsen, // third stall grows: 1 -> 2
            Move::Worsen,
            Move::Improve, // new best at one stall: resets to 1
            Move::Worsen,
            Move::Worsen,
            Move::Improve, // new best at two stalls: resets again
            Move::Worsen,
        ],
        reactive(1, 5, 3),
        AcceptancePolicy::greedy(),
    );
    assert_eq!(sizes, [1, 1, 1, 2, 2, 1, 1, 1, 1]);
}

/// The negative control: a run that never stalls never grows. Every
/// iteration improves the best, so the schedule stays at its initial
/// size for the whole run even though the stall bound is one — the
/// tightest bound that would grow on any misclassified iteration.
#[test]
fn a_run_that_never_stalls_never_grows() {
    let sizes = sizes_of_run(
        &[Move::Improve; 8],
        reactive(2, 9, 1),
        AcceptancePolicy::greedy(),
    );
    assert_eq!(sizes, [2; 8]);
}

/// The declaration guard: a ceiling below the initial size is a
/// configuration that could never hold its own starting size, and is
/// refused at construction rather than repaired at runtime.
#[test]
#[should_panic(expected = "ceiling must be at least the initial size")]
fn a_ceiling_below_the_initial_size_is_refused() {
    let _refused = reactive(4, 3, 1);
}

/// The grant-split law for adaptive state: the engine's determinism
/// contract — how the driver splits the budget into grants must never
/// change a trajectory — now covers a proposer that carries mutable
/// state through every pause. The same reactive run driven by one
/// full-budget grant and by single-iteration installments must be
/// bit-identical in events, per-call destroy sizes, and RNG evidence;
/// a schedule that lost or double-counted a stall across a pause
/// boundary would diverge.
#[test]
fn grant_splits_do_not_disturb_a_reactive_schedule() {
    let run = |grants: &[u64]| {
        let (repair, sizes) = ScriptedRecordingRepair::new([
            Move::Worsen,
            Move::Pass,
            Move::Worsen,
            Move::Improve,
            Move::Worsen,
            Move::Worsen,
            Move::Pass,
            Move::Worsen,
        ]);
        let engine =
            support::fixture_engine((LnsProposer::new(repair, ()), reactive(1, 4, 2)), 100, 8, 9);
        let report = support::drive_with_grants(engine, grants.iter().copied());
        let recorded = Rc::try_unwrap(sizes)
            .expect("the engine has dropped its recorder handle")
            .into_inner();
        (report.recorder().events().to_vec(), recorded, report)
    };

    let (whole_events, whole_sizes, whole_report) = run(&[8]);
    let (split_events, split_sizes, split_report) = run(&[1, 1, 1, 1, 1, 1, 1, 1]);

    assert_eq!(split_events, whole_events);
    assert_eq!(split_sizes, whole_sizes);
    assert_eq!(
        whole_sizes,
        [1, 1, 2, 2, 1, 1, 2, 2],
        "the shared trajectory itself is pinned, so the equality above \
         cannot be satisfied by two identically wrong runs"
    );
    assert_eq!(split_report.cause, whole_report.cause);
    assert_eq!(split_report.rng, whole_report.rng);
}

/// The disarmed boundary: a stagnation bound at the stall bound ends
/// every run before a grown size reaches a single repair — growth
/// recorded on one iteration is first used on the next, and stagnation
/// fires at the end of the recording iteration. The reactive schedule
/// is provably inert there: the whole run replays a fixed schedule at
/// the initial size bit-identically, the pinned sizes never leave it,
/// and the run ends `Stagnated`. One step more headroom un-disarms it
/// (the staircase laws above), so this pins the exact boundary.
#[test]
fn a_stagnation_bound_at_the_stall_bound_disarms_growth() {
    let run = |schedule: DestroySchedule| {
        let (repair, sizes) = ScriptedRecordingRepair::new([Move::Worsen; 8]);
        let report = support::fixture_engine_configured(
            (LnsProposer::new(repair, ()), schedule),
            100,
            8,
            9,
            StoppingRule::none()
                .with_stagnation(NonZeroU64::new(3).expect("test bounds are non-zero")),
            AcceptancePolicy::greedy(),
        )
        .run_to_terminal();
        let recorded = Rc::try_unwrap(sizes)
            .expect("the engine has dropped its recorder handle")
            .into_inner();
        (report.recorder().events().to_vec(), recorded, report)
    };

    // Stagnation bound == stall bound: growth is recorded on the third
    // stalled iteration, but the run ends there — the grown size never
    // reaches a repair, and the whole run replays fixed(initial).
    let (reactive_events, reactive_sizes, reactive_report) = run(reactive(1, 4, 3));
    let (fixed_events, fixed_sizes, fixed_report) = run(DestroySchedule::fixed(destroy_size(1)));
    assert_eq!(reactive_events, fixed_events);
    assert_eq!(reactive_sizes, fixed_sizes);
    assert_eq!(
        reactive_sizes,
        [1, 1, 1],
        "no repair ever sees a grown size"
    );
    assert!(matches!(
        reactive_report.cause,
        constraint_solver_lns::TerminalCause::Stagnated { .. }
    ));
    assert_eq!(reactive_report.rng, fixed_report.rng);

    // The negative control one step past the boundary: with the same
    // schedule and one more iteration of stagnation headroom, the
    // grown size reaches the fourth repair call.
    let (repair, sizes) = ScriptedRecordingRepair::new([Move::Worsen; 8]);
    let report = support::fixture_engine_configured(
        (LnsProposer::new(repair, ()), reactive(1, 4, 3)),
        100,
        8,
        9,
        StoppingRule::none().with_stagnation(NonZeroU64::new(4).expect("test bounds are non-zero")),
        AcceptancePolicy::greedy(),
    )
    .run_to_terminal();
    let recorded = Rc::try_unwrap(sizes)
        .expect("the engine has dropped its recorder handle")
        .into_inner();
    assert_eq!(
        recorded,
        [1, 1, 1, 2],
        "one more iteration un-disarms growth"
    );
    assert!(matches!(
        report.cause,
        constraint_solver_lns::TerminalCause::Stagnated { .. }
    ));
}
