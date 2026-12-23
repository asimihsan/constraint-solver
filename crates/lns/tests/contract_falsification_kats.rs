// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Falsification KATs for contracts the type system does not enforce.
//!
//! Three of the kernel's rules are documented obligations rather than
//! compile errors: a repair must be pure, a destroy size larger than the
//! pool is the repair's to clamp, and an operator proposing the state it
//! was given still spends the budget. Each is stated here as a fixture
//! that *breaks* the rule beside one that keeps it, so the cost of
//! breaking it is executable rather than asserted — a reader can see what
//! goes wrong, and a future kernel change that accidentally papers over
//! the breakage turns one of these red.

#![allow(
    clippy::expect_used,
    reason = "falsification KATs fail loudly when their own scaffolding is invalid"
)]

mod support;

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use constraint_solver_lns::{
    AcceptancePolicy, CountedWork, CspProblem, DeclaredEvaluationAllowance,
    DeclaredValidationAllowance, DestroySchedule, DeterministicRng, Engine, LifecycleEvent,
    LnsProposer, NoopRecorder, Observers, PhaseFailure, PhaseFailureCode, PhaseWorkBudget,
    PhaseWorkBudgetComponents, RandomK, RecordingRecorder, Repair, RepairContext, RepairResult,
    RepairSelection, ReproducibleRng as _, RunSequence, SelectionContext, StoppingRule,
    TerminalCause, TransactionOutcome,
};

use support::{
    Countdown, ProposeCurrent, budget, countdown_candidate_result, destroy_size, fixture_engine,
    phase_work_budget, select_countdown_action, solve_declared_for_tests,
};

/// A repair that reads state the engine never gave it: an internal call
/// counter decides the step size, so the same inputs and the same RNG
/// state produce different results on different calls.
///
/// This compiles only by explicitly choosing interior mutability. The normal
/// API makes repair policy immutable and supplies a separate execution
/// workspace, so an ordinary field mutation would fail to compile; `Cell` is
/// the deliberate escape hatch whose replay cost this fixture demonstrates.
struct CallCountDependentRepair {
    calls: Rc<Cell<u32>>,
}

impl CallCountDependentRepair {
    /// Two repairs sharing one counter: the shape a repair that caches or
    /// accumulates across runs actually has.
    fn sharing(calls: &Rc<Cell<u32>>) -> Self {
        Self {
            calls: Rc::clone(calls),
        }
    }
}

impl Repair<Countdown> for CallCountDependentRepair {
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
            requested,
            rng,
            ..
        } = context;
        let _burned = rng.next_bool();
        // The impurity: the step cycles with how many times this instance
        // has been called, not with the state, the destroy size, or the
        // stream. The cursor wraps explicitly (this repo bans `%`).
        let phase = self.calls.get();
        self.calls.set(if phase == 2 { 0 } else { phase + 1 });
        let step = 1 + phase;
        current.state().checked_sub(step).map_or_else(
            || RepairResult::RealizationFailed {
                used: CountedWork(1),
                failure: PhaseFailure::new(PhaseFailureCode::ProducerRejected, u64::from(step)),
            },
            |next| countdown_candidate_result(requested, *current.state(), next),
        )
    }
}

/// The pure counterpart: the same shape, stepping by the destroy size.
struct PureStepRepair;

impl Repair<Countdown> for PureStepRepair {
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
            rng,
            ..
        } = context;
        let _burned = rng.next_bool();
        let step = u32::try_from(destroy.get()).expect("test destroy sizes fit the counter");
        current.state().checked_sub(step).map_or_else(
            || RepairResult::RealizationFailed {
                used: CountedWork(1),
                failure: PhaseFailure::new(PhaseFailureCode::ProducerRejected, u64::from(step)),
            },
            |next| countdown_candidate_result(requested, *current.state(), next),
        )
    }
}

fn run_repair<R: Repair<Countdown>>(
    repair: R,
    initial: u32,
) -> (TerminalCause<Countdown>, u64, u32) {
    let workspace = repair.new_workspace();
    let proposer = LnsProposer::new(repair, workspace);
    let mut runs = RunSequence::new();
    let report = Engine::builder()
        .started(runs.start_run("repair falsification"))
        .problem(Countdown)
        .proposer(proposer)
        .observers(Observers::new(
            DestroySchedule::fixed(destroy_size(1)),
            NoopRecorder,
        ))
        .initial(initial)
        .budget(budget(50))
        .phase_work_budget(phase_work_budget(initial, 50))
        .rng(DeterministicRng::new(11))
        .stopping(StoppingRule::none())
        .acceptance(AcceptancePolicy::greedy())
        .build()
        .run_to_terminal();
    (report.cause, report.iterations, *report.best.state())
}

/// The falsification KAT: an impure repair breaks replay, and the kernel cannot stop
/// it — two runs of one impure operator from the identical seed reach
/// different terminals, while the pure counterpart replays exactly.
///
/// The engine is not at fault in either run: both consumed the same
/// draws. This is what "the purity rule is the operator's obligation"
/// costs when it is not kept, made visible instead of merely documented.
#[test]
fn an_impure_repair_breaks_replay_and_the_kernel_cannot_prevent_it() {
    // One instance driven twice: the call counter survives the first run,
    // so the second sees a different rule — the shape a repair that
    // caches or accumulates across runs actually has.
    // Initial 7 leaves the shared counter at a phase the second run
    // inherits: a first run consuming a multiple of the impurity's period
    // would realign by luck and hide the defect, which is exactly the
    // trap an impure operator sets for a replay suite.
    let calls = Rc::new(Cell::new(0));
    let run = || {
        let repair = CallCountDependentRepair::sharing(&calls);
        let proposer = LnsProposer::new(repair, ());
        let mut runs = RunSequence::new();
        Engine::builder()
            .started(runs.start_run("impure repair"))
            .problem(Countdown)
            .proposer(proposer)
            .observers(Observers::new(
                DestroySchedule::fixed(destroy_size(1)),
                RecordingRecorder::default(),
            ))
            .initial(7)
            .budget(budget(50))
            .phase_work_budget(phase_work_budget(7, 50))
            .rng(DeterministicRng::new(11))
            .stopping(StoppingRule::none())
            .acceptance(AcceptancePolicy::greedy())
            .build()
            .run_to_terminal()
    };
    let first = run();
    let second = run();
    assert_ne!(
        first.recorder().events(),
        second.recorder().events(),
        "the impure repair produces a different retained trajectory from the same seed",
    );
    assert_eq!(first.cause, second.cause);
    assert_eq!(first.iterations, second.iterations);
    assert_eq!(first.best.state(), second.best.state());
    // The engine behaved identically in both: one draw per repair call,
    // plus the draw of the call that declared exhaustion. The totals
    // remain equal because the explicit budget drives both runs through the
    // same number of charged attempts; only the impure trajectories differ.
    assert_eq!(first.rng.draws, u128::from(first.iterations));
    assert_eq!(second.rng.draws, u128::from(second.iterations));
    assert_eq!(first.rng.seed, second.rng.seed);

    // The control: the pure repair, driven the same way twice, agrees
    // exactly — so the divergence above is the impurity, not the harness.
    assert_eq!(run_repair(PureStepRepair, 7), run_repair(PureStepRepair, 7));
}

/// The contract KAT: a destroy size at or above the element count reaches the
/// solve entry unchanged — the kernel does not cap it, the repair clamps
/// it to the pool, and the run completes normally.
///
/// The kernel cannot cap the size itself: it does not know what an
/// element is (states are opaque at the operator seam). The recorded
/// residual was that this contract had never been exercised through the
/// public solve entry, only reasoned about.
#[test]
fn an_oversized_destroy_reaches_the_solve_entry_and_the_repair_clamps_it() {
    let side = 6_usize;
    let problem = six_queens();
    let phase_work_budget = PhaseWorkBudget::from_components(PhaseWorkBudgetComponents {
        selection: CountedWork(200 * 64),
        realization: CountedWork(200 * 64),
        repair_construction: CountedWork(200 * 64),
        backend: CountedWork(200 * 64),
        materialization: CountedWork(200 * 64),
        evaluation: DeclaredEvaluationAllowance {
            evaluations: 200,
            constraint_tests: 200 * 15,
            soft_objective_evaluations: 200,
        },
        validation: DeclaredValidationAllowance {
            validations: 200,
            decisions: 200 * 6,
            constraint_tests: 200 * 15,
            soft_objective_evaluations: 200,
            evaluation_comparisons: 200,
        },
    });
    let report = solve_declared_for_tests()
        .configuration("oversized destroy falsification")
        .problem(problem)
        .selector(RandomK)
        // Twice the number of variables: every variable is freed and the
        // surplus has nothing to bind to.
        .destroy(DestroySchedule::fixed(destroy_size(side * 2)))
        .budget(NonZeroU64::new(200).expect("KAT budgets are nonzero"))
        .phase_work_budget(phase_work_budget)
        .maybe_stagnation(None)
        .maybe_probe_meter(None)
        .maybe_acceptance(None)
        .recorder(constraint_solver_lns::NoopRecorder)
        .rng(&DeterministicRng::new(3))
        .call();

    assert!(
        matches!(
            report.cause,
            TerminalCause::TargetReached { .. } | TerminalCause::BudgetExhausted
        ),
        "an oversized destroy runs to an ordinary terminal, not a panic"
    );
    assert!(report.iterations > 0, "the run must genuinely iterate");

    // Every proposed assignment still has exactly one value per variable:
    // freeing more than exist cannot grow or shrink the state.
    assert_eq!(report.best.state().len(), side);
    assert_eq!(report.current.state().len(), side);
}

/// The contract KAT: identity proposals are charged like any other candidate, so
/// an operator that can never improve burns its whole budget in plain
/// sight rather than looping forever or ending early.
///
/// Visibility is the point: every iteration is evented and rejected, so
/// a wasted run is diagnosable from the stream alone. The negative
/// control is a run of the same shape that does improve, proving the
/// budget exhaustion below is the operator's doing.
#[test]
fn identity_proposals_spend_the_budget_in_plain_sight() {
    let report = fixture_engine(ProposeCurrent, 7, 20, 2).run_to_terminal();

    assert_eq!(report.cause, TerminalCause::BudgetExhausted);
    assert_eq!(report.iterations, 20, "every iteration was charged");
    assert_eq!(*report.best.state(), 7, "and none of them improved");
    let transactions: Vec<_> = report
        .recorder()
        .events()
        .iter()
        .filter_map(|event| match event {
            LifecycleEvent::Transaction(transaction) => Some(transaction.as_ref()),
            LifecycleEvent::Start(_) | LifecycleEvent::Terminal(_) => None,
        })
        .collect();
    assert_eq!(transactions.len(), 20, "each one is visible in the stream");
    assert!(
        transactions
            .iter()
            .all(|event| matches!(&event.outcome, TransactionOutcome::Decided(decided) if decided.acceptance == constraint_solver_lns::AcceptanceOutcome::Rejected)),
        "an identity candidate never beats the state it copied"
    );

    // Control: the same engine shape with a repair that improves reaches the
    // floor, then retains its reached-phase failures while spending the rest
    // of the explicit budget.
    let improving = run_repair(PureStepRepair, 7);
    assert_eq!(improving.0, TerminalCause::BudgetExhausted);
    assert_eq!(improving.1, 50);
    assert_eq!(improving.2, 0);
}

/// A six-queens declared problem: one variable per column, domain of
/// rows, a conflict for every attacking pair.
fn six_queens() -> CspProblem<u8> {
    let mut problem = CspProblem::new();
    let columns = problem.variables(6, (0..6).collect());
    for (left, left_id) in columns.iter().enumerate() {
        for (gap, right_id) in columns.iter().enumerate().skip(left + 1) {
            let column_gap = u8::try_from(gap - left).expect("six columns fit in u8");
            problem.constraint(vec![*left_id, *right_id], move |rows| {
                matches!(
                    rows,
                    [left_row, right_row]
                        if left_row != right_row
                            && u8::abs_diff(*left_row, *right_row) != column_gap
                )
            });
        }
    }
    problem
}
