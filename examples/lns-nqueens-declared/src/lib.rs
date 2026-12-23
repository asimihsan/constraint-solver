// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! N-queens as a declared constraint-satisfaction problem.
//!
//! This is the whole of the user's work at the declared layer: name the
//! variables and their domains, state the constraints, and hand the
//! problem to the library's min-conflicts search
//! ([`constraint_solver_lns::Engine`]). Everything the
//! sibling walkthroughs wrote by hand — evaluation, the conflict
//! bookkeeping, the repair, the solve loop — is derived from the
//! declaration.
//!
//! The formulation is the complete-state one of Russell & Norvig, *AIMA*
//! (4th ed.), §5.4 via §4.1: one variable per column holding the queen's
//! row, and one no-attack constraint per column pair (unequal rows,
//! unequal diagonals). The harness proves this declaration equivalent to
//! the hand-written attacking-pairs oracle of the hill-climbing
//! walkthrough: the derived violation count equals the oracle's pair
//! count on every board.

use std::num::{NonZeroU64, NonZeroUsize};

use constraint_solver_lns::CspProblem;
use constraint_solver_lns::{
    AcceptanceOutcome, AcceptancePolicy, CountedWork, DeclaredEvaluationAllowance,
    DeclaredValidationAllowance, DeclaredWorkSpec, DestroySchedule, DestroySize, DeterministicRng,
    Engine, FeasibilityFirstScore, IterationBudget, LifecycleEvent, LifecycleEventFor, LnsProposer,
    MinConflictsRepair, NoQuality, Observers, PhaseWorkBudget, PhaseWorkBudgetComponents, Problem,
    ReactiveDestroy, RecordingRecorder, Repair, ReproducibleRng as _, RunSequence, SelectFreed,
    StoppingRule, TerminalResult, TransactionOutcome, ViolationCount,
};

/// The runner's published configuration, shared with the acceptance-law
/// harness so the pinned measured counts and the runner's narrative can
/// never silently describe different configurations.
pub mod runner_config {
    /// Board side (and queen count) of the scanned instance.
    pub const BOARD_SIDE: u8 = 16;
    /// How many seeds the scan covers.
    pub const SEEDS_TO_SCAN: u64 = 100;
    /// Iteration budget per seed.
    pub const BUDGET_PER_SEED: u64 = 2_000;
    /// Destroy size (columns freed per move).
    pub const COLUMNS_TO_DESTROY: usize = 2;
    /// The late-acceptance arm's fitness-array length.
    pub const LATE_ACCEPTANCE_HISTORY: usize = 50;
    /// The reactive destroy arm's size ceiling.
    pub const REACTIVE_CEILING: usize = 8;
    /// The reactive destroy arm's stall bound: consecutive charged
    /// iterations without a new best before one growth step.
    pub const REACTIVE_GROW_AFTER: u64 = 50;
    /// The seed whose destroy-size staircase the runner narrates.
    pub const STAIRCASE_SEED: u64 = 17;
}

/// The runner's reactive destroy schedule, built from the published
/// [`runner_config`] constants so the runner's narrative and the pinned
/// laws can never silently describe different schedules.
///
/// # Panics
///
/// Panics if the published constants are zero — a configuration error,
/// not a search state.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "the published constants are compile-time literals; a zero is a \
              configuration defect that must fail loudly at first use"
)]
pub fn reactive_schedule() -> DestroySchedule {
    DestroySchedule::reactive(ReactiveDestroy {
        initial: DestroySize::new(
            NonZeroUsize::new(runner_config::COLUMNS_TO_DESTROY)
                .expect("the published destroy size is non-zero"),
        ),
        ceiling: DestroySize::new(
            NonZeroUsize::new(runner_config::REACTIVE_CEILING)
                .expect("the published ceiling is non-zero"),
        ),
        grow_after: NonZeroU64::new(runner_config::REACTIVE_GROW_AFTER)
            .expect("the published stall bound is non-zero"),
    })
}

/// The destroy sizes a recorded run used, as `(size, consecutive
/// iterations)` runs.
///
/// Replayed, not observed: the event stream is fed through a fresh copy
/// of the run's schedule, reading the size before each event and
/// advancing on whether it was a new best — exactly the feed the engine
/// gives the live schedule, so the reconstruction is faithful to the
/// recorded run.
#[must_use]
pub fn staircase<Configuration, P: Problem>(
    mut schedule: DestroySchedule,
    events: &[LifecycleEventFor<Configuration, P>],
) -> Vec<(usize, u64)> {
    let mut runs: Vec<(usize, u64)> = Vec::new();
    for event in events {
        let LifecycleEvent::Transaction(transaction) = event else {
            continue;
        };
        let size = schedule.next_size().get();
        match runs.last_mut() {
            Some((last, count)) if *last == size => *count += 1,
            _ => runs.push((size, 1)),
        }
        let new_best = matches!(
            &transaction.outcome,
            TransactionOutcome::Decided(decided)
                if decided.acceptance == AcceptanceOutcome::NewBest
        );
        schedule.record(new_best);
    }
    runs
}

/// Declares `n`-queens: variables are columns, values are rows, and each
/// column pair carries one no-attack constraint.
#[must_use]
pub fn n_queens(n: u8) -> CspProblem<u8> {
    let mut problem = CspProblem::new();
    let columns = problem.variables(u32::from(n), (0..n).collect());
    for (left, left_id) in columns.iter().enumerate() {
        for (gap, right_id) in columns.iter().enumerate().skip(left + 1) {
            let column_gap = u8::try_from(gap - left).unwrap_or(u8::MAX);
            problem.constraint(vec![*left_id, *right_id], move |rows| {
                matches!(
                    rows,
                    [left_row, right_row]
                        if left_row != right_row && left_row.abs_diff(*right_row) != column_gap
                )
            });
        }
    }
    problem
}

/// Runs declared n-queens with a typed recorder for consumers that need the
/// engine-owned lifecycle stream.
pub type RecordedSolveResult =
    TerminalResult<(), CspProblem<u8>, DestroySchedule, RecordingRecorder<(), CspProblem<u8>>>;

/// Named inputs for one recorded declared n-queens run.
pub struct RecordedSolveRequest<'rng, S> {
    /// Board side and queen count.
    pub n: u8,
    /// Variable selector used by min-conflicts repair.
    pub selector: S,
    /// Destroy-size schedule observed across the run.
    pub schedule: DestroySchedule,
    /// Charged iteration budget.
    pub budget: NonZeroU64,
    /// Reproducible RNG root from which phase streams are forked.
    pub rng: &'rng DeterministicRng,
    /// Candidate acceptance policy.
    pub acceptance: AcceptancePolicy,
    /// Optional consecutive-iteration stagnation limit.
    pub stagnation: Option<NonZeroU64>,
}

/// Runs declared n-queens with a typed recorder for consumers that need the
/// engine-owned lifecycle stream.
pub fn solve_recorded<S>(request: RecordedSolveRequest<'_, S>) -> RecordedSolveResult
where
    S: SelectFreed<CspProblem<u8>>,
{
    let RecordedSolveRequest {
        n,
        selector,
        schedule,
        budget,
        rng,
        acceptance,
        stagnation,
    } = request;
    let problem = n_queens(n);
    let iterations = budget.get();
    let decisions = u64::from(n);
    let constraints = decisions
        .saturating_mul(decisions.saturating_sub(1))
        .saturating_div(2);
    let phase_work_budget =
        PhaseWorkBudget::<DeclaredWorkSpec>::from_components(PhaseWorkBudgetComponents {
            selection: CountedWork(
                iterations
                    .saturating_mul(decisions.max(1))
                    .saturating_mul(64),
            ),
            realization: CountedWork(
                iterations
                    .saturating_mul(decisions.max(1))
                    .saturating_mul(64),
            ),
            repair_construction: CountedWork(
                iterations
                    .saturating_mul(decisions.max(1))
                    .saturating_mul(64),
            ),
            backend: CountedWork(
                iterations
                    .saturating_mul(decisions.max(1))
                    .saturating_mul(64),
            ),
            materialization: CountedWork(
                iterations
                    .saturating_mul(decisions.max(1))
                    .saturating_mul(64),
            ),
            evaluation: DeclaredEvaluationAllowance {
                evaluations: iterations,
                constraint_tests: iterations.saturating_mul(constraints),
                soft_objective_evaluations: iterations,
            },
            validation: DeclaredValidationAllowance {
                validations: iterations,
                decisions: iterations.saturating_mul(decisions),
                constraint_tests: iterations.saturating_mul(constraints),
                soft_objective_evaluations: iterations,
                evaluation_comparisons: iterations,
            },
        });
    let mut init_rng = rng.fork("initial-assignment");
    let initial = problem.random_assignment(&mut init_rng);
    let solution = FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality);
    let mut stopping = StoppingRule::none().with_target(solution);
    if let Some(bound) = stagnation {
        stopping = stopping.with_stagnation(bound);
    }
    let repair = MinConflictsRepair::new(selector);
    let workspace = <MinConflictsRepair<S> as Repair<CspProblem<u8>>>::new_workspace(&repair);
    let proposer = LnsProposer::new(repair, workspace);
    let mut runs = RunSequence::new();
    Engine::builder()
        .started(runs.start_run(()))
        .problem(problem)
        .proposer(proposer)
        .observers(Observers::new(schedule, RecordingRecorder::default()))
        .initial(initial)
        .budget(IterationBudget::iterations(budget))
        .phase_work_budget(phase_work_budget)
        .rng(rng.fork("search"))
        .stopping(stopping)
        .acceptance(acceptance)
        .build()
        .run_to_terminal()
}
