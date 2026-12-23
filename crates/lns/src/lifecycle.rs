// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! The single LNS v2 lifecycle authority.

use std::num::NonZeroU64;
use std::sync::Arc;

use deterministic_rng::{DeterministicRng, ReproducibleRng as _};

use crate::acceptance::{AcceptancePolicy, AcceptanceReplay};
use crate::event::{
    EventRecorder, IterationOrdinal, LifecycleEvent, LifecycleEventFor, Observers, PolicyState,
    RunStart, StateOccurrence, StateOrdinal, TerminalEvent,
};
use crate::proposal::RunBinding;
use crate::run::StartedRun;
use crate::search::{EvaluatedState, Problem, Propose, RunSetupEvaluation};
use crate::stopping::StoppingRule;
use crate::work::{
    IterationBudget, IterationGrant, PhaseWorkBudget, PhaseWorkRemaining, WorkPermitBinding,
};

/// Typed terminal causes and terminal result.
pub mod terminal;
mod transaction;
mod validation;

pub use terminal::{TerminalCause, TerminalResult, TerminalResultFor};
use transaction::TransactionRan;

/// Result of advancing the engine by one grant.
pub enum Advance<Configuration, P, Proposer, Policy, Recorder>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    /// Grant ended while run budget remains.
    Paused(Engine<Configuration, P, Proposer, Policy, Recorder>),
    /// Run reached one typed terminal.
    Terminal(TerminalResultFor<Configuration, P, Policy, Recorder>),
}

/// Resumable engine with one private observer fan-out.
pub struct Engine<Configuration, P, Proposer, Policy, Recorder>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    run: crate::RunOrdinal,
    configuration: Configuration,
    binding: RunBinding,
    // One run-long allocation keeps consuming pause/resume values compact even
    // when a caller's executable problem is structurally large.
    problem: Box<P>,
    inventory: Arc<P::Inventory>,
    proposer: Proposer,
    observers: Observers<Policy, Recorder>,
    rng: DeterministicRng,
    current: EvaluatedState<P>,
    setup_work: crate::search::EvaluationUsed<P>,
    current_occurrence: StateOccurrence<P::StateKey>,
    best: EvaluatedState<P>,
    budget_remaining: u64,
    iterations: u64,
    next_transaction: u64,
    next_state: u64,
    stopping: StoppingRule<P::Quality>,
    acceptance: AcceptanceReplay<P::Quality>,
    last_promotion_iteration: u64,
    phase_work_budget: PhaseWorkBudget<P::Work>,
    phase_work_remaining: PhaseWorkRemaining<P::Work>,
    work_binding: WorkPermitBinding,
}

#[bon::bon]
impl<Configuration, P, Proposer, Policy, Recorder>
    Engine<Configuration, P, Proposer, Policy, Recorder>
where
    Configuration: Clone + Eq,
    P: Problem,
    Policy: PolicyState<Configuration, P>,
    Proposer: Propose<P, PolicyView = Policy::View>,
    Recorder: EventRecorder<Configuration, P>,
{
    /// Starts one caller-minted run and records its start exactly once.
    #[builder(
        start_fn(name = builder, vis = "pub", doc {
            /// Builds a resumable LNS run from its named authorities.
            ///
            /// All fields are required so the run's problem, proposal
            /// lifecycle, work allowances, and stopping policy remain
            /// explicit at the call site.
        }),
        builder_type(vis = "pub")
    )]
    fn new(
        started: StartedRun<Configuration>,
        problem: P,
        proposer: Proposer,
        observers: Observers<Policy, Recorder>,
        initial: P::State,
        budget: IterationBudget,
        phase_work_budget: PhaseWorkBudget<P::Work>,
        rng: DeterministicRng,
        stopping: StoppingRule<P::Quality>,
        acceptance: AcceptancePolicy,
    ) -> Self {
        let (run, configuration) = started.into_parts();
        let inventory = Arc::new(problem.inventory().clone());
        let setup = RunSetupEvaluation::evaluate(&problem, initial);
        let (seed, setup_work) = setup.into_parts();
        let initial_occurrence = StateOccurrence::new(
            StateOrdinal::new(0),
            problem.state_key(seed.state()).clone(),
        );
        assert!(
            problem.inventory() == inventory.as_ref(),
            "the problem inventory must equal the frozen run-start baseline"
        );
        let acceptance_state = AcceptanceReplay::new(&acceptance, seed.score());
        let mut engine = Self {
            run,
            configuration: configuration.clone(),
            binding: RunBinding::new(run),
            problem: Box::new(problem),
            inventory: Arc::clone(&inventory),
            proposer,
            observers,
            rng,
            current: seed.clone(),
            setup_work,
            current_occurrence: initial_occurrence.clone(),
            best: seed,
            budget_remaining: budget.get(),
            iterations: 0,
            next_transaction: 0,
            next_state: 1,
            stopping,
            acceptance: acceptance_state,
            last_promotion_iteration: 0,
            phase_work_remaining: phase_work_budget.remaining(),
            phase_work_budget,
            work_binding: WorkPermitBinding,
        };
        let start = LifecycleEvent::Start(RunStart {
            run,
            configuration,
            inventory,
            initial: initial_occurrence,
            initial_score: engine.current.score(),
            setup_work: engine.setup_work.clone(),
            phase_work_budget: engine.phase_work_budget.clone(),
            budget_iterations: budget.get(),
            acceptance,
            rng: engine.rng.evidence(),
        });
        engine.record_event(start);
        engine
    }

    /// Remaining iteration budget.
    pub const fn budget_remaining(&self) -> u64 {
        self.budget_remaining
    }

    /// Caller-minted run occurrence.
    pub const fn run(&self) -> crate::RunOrdinal {
        self.run
    }

    /// Full readable run configuration.
    pub const fn configuration(&self) -> &Configuration {
        &self.configuration
    }

    /// Number of charged iterations.
    pub const fn iterations(&self) -> u64 {
        self.iterations
    }

    /// Current evaluated state.
    pub const fn current(&self) -> &EvaluatedState<P> {
        &self.current
    }

    /// Best evaluated state.
    pub const fn best(&self) -> &EvaluatedState<P> {
        &self.best
    }

    /// Remaining phase allowances after the last completed transaction.
    pub const fn phase_work_remaining(&self) -> &PhaseWorkRemaining<P::Work> {
        &self.phase_work_remaining
    }

    /// Typed recorder owned across pause/resume.
    pub const fn recorder(&self) -> &Recorder {
        self.observers.recorder()
    }

    /// Runs until one typed terminal.
    pub fn run_to_terminal(mut self) -> TerminalResultFor<Configuration, P, Policy, Recorder> {
        loop {
            let Some(remaining) = NonZeroU64::new(self.budget_remaining) else {
                return self.into_terminal(TerminalCause::BudgetExhausted);
            };
            match self.advance(IterationGrant::iterations(remaining)) {
                Advance::Paused(engine) => self = engine,
                Advance::Terminal(result) => return result,
            }
        }
    }

    /// Runs complete transactions until the grant ends or the run terminates.
    pub fn advance(
        mut self,
        grant: IterationGrant,
    ) -> Advance<Configuration, P, Proposer, Policy, Recorder> {
        if let Some(cause) = self.stopping_cause() {
            return Advance::Terminal(self.into_terminal(cause));
        }
        let mut grant_remaining = grant.get();
        while grant_remaining > 0 && self.budget_remaining > 0 {
            match transaction::run_transaction(&mut self) {
                TransactionRan::Charged => {
                    grant_remaining -= 1;
                    if let Some(cause) = self.stopping_cause() {
                        return Advance::Terminal(self.into_terminal(cause));
                    }
                }
                TransactionRan::Exhausted(cause) => {
                    return Advance::Terminal(self.into_terminal(cause));
                }
            }
        }
        if self.budget_remaining == 0 {
            Advance::Terminal(self.into_terminal(TerminalCause::BudgetExhausted))
        } else {
            Advance::Paused(self)
        }
    }

    /// Explicitly abandons a paused run.
    pub fn finish(self) -> TerminalResultFor<Configuration, P, Policy, Recorder> {
        let budget_remaining = self.budget_remaining;
        self.into_terminal(TerminalCause::Abandoned { budget_remaining })
    }

    fn spend(&mut self) -> IterationOrdinal {
        let ordinal = IterationOrdinal::new(self.iterations);
        assert!(
            self.iterations < u64::MAX,
            "iteration ordinal space exhausted"
        );
        self.iterations += 1;
        self.budget_remaining -= 1;
        ordinal
    }

    fn phase_work_for_transaction(&self) -> PhaseWorkRemaining<P::Work> {
        self.phase_work_remaining.clone()
    }

    fn restore_phase_work(&mut self, remaining: PhaseWorkRemaining<P::Work>) {
        self.phase_work_remaining = remaining;
    }

    fn assert_inventory(&self, boundary: &str) {
        assert!(
            self.problem.inventory() == self.inventory.as_ref(),
            "the problem inventory must equal the run-start baseline {boundary}"
        );
    }

    fn stopping_cause(&self) -> Option<TerminalCause<P>> {
        if self.stopping.feasibility_target() && self.best.score().violations().get() == 0 {
            return Some(TerminalCause::FeasibilityReached {
                budget_remaining: self.budget_remaining,
            });
        }
        if let Some(target) = self.stopping.target()
            && self.best.score() <= target
        {
            return Some(TerminalCause::TargetReached {
                budget_remaining: self.budget_remaining,
            });
        }
        if let Some(bound) = self.stopping.stagnation() {
            let since_best = self.iterations - self.last_promotion_iteration;
            if since_best >= bound.get() {
                return Some(TerminalCause::Stagnated {
                    budget_remaining: self.budget_remaining,
                    since_best,
                });
            }
        }
        None
    }

    /// The only observer/event-stream mutation site.
    fn record_event(&mut self, event: LifecycleEventFor<Configuration, P>) {
        self.assert_inventory("before event emission");
        self.observers.policy.observe(&event);
        self.observers.recorder.record(&event);
    }

    fn into_terminal(
        mut self,
        cause: TerminalCause<P>,
    ) -> TerminalResultFor<Configuration, P, Policy, Recorder> {
        let rng = self.rng.evidence();
        let phase_work_budget = self.phase_work_budget.clone();
        let phase_work_remaining = self.phase_work_remaining.clone();
        let terminal_event = LifecycleEvent::Terminal(TerminalEvent {
            cause: cause.clone(),
            iterations: self.iterations,
            budget_remaining: self.budget_remaining,
            rng: rng.clone(),
            phase_work_budget: phase_work_budget.clone(),
            phase_work_remaining: phase_work_remaining.clone(),
        });
        self.record_event(terminal_event);
        TerminalResult {
            run: self.run,
            configuration: self.configuration,
            problem: *self.problem,
            inventory: self.inventory,
            setup_work: self.setup_work,
            current_occurrence: self.current_occurrence,
            cause,
            best: self.best,
            current: self.current,
            iterations: self.iterations,
            budget_remaining: self.budget_remaining,
            rng,
            stopping: self.stopping,
            acceptance: self.acceptance,
            phase_work_budget,
            phase_work_remaining,
            observers: self.observers,
        }
    }
}
