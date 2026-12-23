// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Owned LNS v2 lifecycle evidence.

#![expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "observer mutation stays private to the sibling lifecycle module"
)]

mod debug;
mod ordinals;
mod retention;
mod transaction;

pub use ordinals::{
    ActionOrdinal, CandidateOrdinal, IterationOrdinal, RunOrdinal, StateOrdinal, TransactionOrdinal,
};
pub use retention::{
    BoundedRecorder, DeclaredRecorder, InvalidRetentionCapacity, RetentionCapacity,
    RetentionPolicy, RetentionSummary, SummaryRecorder,
};
pub use transaction::{
    AcceptanceOutcome, AttemptedCandidateEvidence, CandidateDecisionEvidence, ContractViolation,
    ExhaustedCause, ExhaustedTransaction, ExhaustionCause, FinalValidationFailure,
    InvalidCandidateSubmission, MaterializedPass, PassCause, PassedTransaction,
    PreMaterializationPass, StateOccurrence, TransactionEvent, TransactionOutcome,
    UnavailableActionEvidence,
};

use std::sync::Arc;

use crate::acceptance::AcceptancePolicy;
use crate::lifecycle::TerminalCause;
use crate::search::{EvaluatedState, Problem};
use crate::work::{PhaseWorkBudget, PhaseWorkRemaining};

/// Readable record emitted before any transaction.
pub struct RunStart<Configuration, P: Problem> {
    /// Caller-minted run occurrence.
    pub run: RunOrdinal,
    /// Full caller-supplied configuration.
    pub configuration: Configuration,
    /// Full readable problem inventory.
    pub inventory: Arc<P::Inventory>,
    /// Initial state occurrence and exact key.
    pub initial: StateOccurrence<P::StateKey>,
    /// Initial evaluated score.
    pub initial_score: crate::Score<P>,
    /// Exact setup evaluation work, retained separately from transaction work.
    pub setup_work: crate::search::EvaluationUsed<P>,
    /// Initial named transaction phase allowances.
    pub phase_work_budget: PhaseWorkBudget<P::Work>,
    /// Whole iteration budget.
    pub budget_iterations: u64,
    /// Acceptance policy used by the engine.
    pub acceptance: AcceptancePolicy,
    /// Deterministic RNG replay point before the first proposer call.
    pub rng: deterministic_rng::RngEvidence,
}

impl<Configuration: Clone, P: Problem> Clone for RunStart<Configuration, P> {
    fn clone(&self) -> Self {
        Self {
            run: self.run,
            configuration: self.configuration.clone(),
            inventory: Arc::clone(&self.inventory),
            initial: self.initial.clone(),
            initial_score: self.initial_score,
            setup_work: self.setup_work.clone(),
            phase_work_budget: self.phase_work_budget.clone(),
            budget_iterations: self.budget_iterations,
            acceptance: self.acceptance.clone(),
            rng: self.rng.clone(),
        }
    }
}

impl<Configuration: PartialEq, P: Problem> PartialEq for RunStart<Configuration, P> {
    fn eq(&self, other: &Self) -> bool {
        self.run == other.run
            && self.configuration == other.configuration
            && self.inventory == other.inventory
            && self.initial == other.initial
            && self.initial_score == other.initial_score
            && self.setup_work == other.setup_work
            && self.phase_work_budget == other.phase_work_budget
            && self.budget_iterations == other.budget_iterations
            && self.acceptance == other.acceptance
            && self.rng == other.rng
    }
}

impl<Configuration: Eq, P: Problem> Eq for RunStart<Configuration, P> {}

/// Readable record emitted exactly once when a run terminates.
pub struct TerminalEvent<P: Problem> {
    /// Typed terminal cause.
    pub cause: TerminalCause<P>,
    /// Number of charged iterations.
    pub iterations: u64,
    /// Remaining iteration budget.
    pub budget_remaining: u64,
    /// Deterministic RNG replay point at terminal.
    pub rng: deterministic_rng::RngEvidence,
    /// Initial named transaction phase allowances.
    pub phase_work_budget: PhaseWorkBudget<P::Work>,
    /// Exact final allowance vector after all accepted reports.
    pub phase_work_remaining: PhaseWorkRemaining<P::Work>,
}

impl<P: Problem> Clone for TerminalEvent<P> {
    fn clone(&self) -> Self {
        Self {
            cause: self.cause.clone(),
            iterations: self.iterations,
            budget_remaining: self.budget_remaining,
            rng: self.rng.clone(),
            phase_work_budget: self.phase_work_budget.clone(),
            phase_work_remaining: self.phase_work_remaining.clone(),
        }
    }
}

impl<P: Problem> PartialEq for TerminalEvent<P> {
    fn eq(&self, other: &Self) -> bool {
        self.cause == other.cause
            && self.iterations == other.iterations
            && self.budget_remaining == other.budget_remaining
            && self.rng == other.rng
            && self.phase_work_budget == other.phase_work_budget
            && self.phase_work_remaining == other.phase_work_remaining
    }
}

impl<P: Problem> Eq for TerminalEvent<P> {}

/// Every engine-owned lifecycle event.
pub enum LifecycleEvent<Configuration, P: Problem> {
    /// Run start.
    Start(RunStart<Configuration, P>),
    /// One completed transaction.
    Transaction(Box<TransactionEvent<P>>),
    /// Run terminal.
    Terminal(TerminalEvent<P>),
}

impl<Configuration: Clone, P: Problem> Clone for LifecycleEvent<Configuration, P> {
    fn clone(&self) -> Self {
        match self {
            Self::Start(start) => Self::Start(start.clone()),
            Self::Transaction(transaction) => Self::Transaction(transaction.clone()),
            Self::Terminal(terminal) => Self::Terminal(terminal.clone()),
        }
    }
}

impl<Configuration: PartialEq, P: Problem> PartialEq for LifecycleEvent<Configuration, P> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Start(left), Self::Start(right)) => left == right,
            (Self::Transaction(left), Self::Transaction(right)) => left == right,
            (Self::Terminal(left), Self::Terminal(right)) => left == right,
            (Self::Start(_), Self::Transaction(_) | Self::Terminal(_))
            | (Self::Transaction(_), Self::Start(_) | Self::Terminal(_))
            | (Self::Terminal(_), Self::Start(_) | Self::Transaction(_)) => false,
        }
    }
}

impl<Configuration: Eq, P: Problem> Eq for LifecycleEvent<Configuration, P> {}

/// Event type named through its problem and readable configuration.
pub type LifecycleEventFor<Configuration, P> = LifecycleEvent<Configuration, P>;

/// Read-only policy projection supplied to proposal selection.
pub trait ReadOnlyPolicy {
    /// Read-only view supplied to the proposer.
    type View: ?Sized;

    /// Returns the current read-only policy view.
    fn view(&self) -> &Self::View;
}

/// Policy state owned by the engine across pause/resume.
pub trait PolicyState<Configuration, P: Problem>: ReadOnlyPolicy {
    /// Observes one engine-owned event exactly once.
    fn observe(&mut self, event: &LifecycleEventFor<Configuration, P>);
}

/// Recorder owned by the engine across pause/resume.
pub trait EventRecorder<Configuration, P: Problem> {
    /// Records one engine-owned event exactly once.
    fn record(&mut self, event: &LifecycleEventFor<Configuration, P>);
}

/// Composition of adaptive policy and evidence recorder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observers<Policy, Recorder> {
    pub(crate) policy: Policy,
    pub(crate) recorder: Recorder,
}

impl<Policy, Recorder> Observers<Policy, Recorder> {
    /// Builds an observer bundle owned by the engine.
    pub const fn new(policy: Policy, recorder: Recorder) -> Self {
        Self { policy, recorder }
    }

    /// Returns the policy state.
    pub const fn policy(&self) -> &Policy {
        &self.policy
    }

    /// Returns the recorder.
    pub const fn recorder(&self) -> &Recorder {
        &self.recorder
    }

    /// Recovers both observers after terminal.
    pub fn into_parts(self) -> (Policy, Recorder) {
        (self.policy, self.recorder)
    }
}

/// Policy state that carries no adaptive data.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NoPolicy;

impl ReadOnlyPolicy for NoPolicy {
    type View = ();

    fn view(&self) -> &Self::View {
        &()
    }
}

impl<Configuration, P: Problem> PolicyState<Configuration, P> for NoPolicy {
    fn observe(&mut self, _event: &LifecycleEventFor<Configuration, P>) {}
}

/// Recorder that intentionally retains nothing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NoopRecorder;

impl<Configuration, P: Problem> EventRecorder<Configuration, P> for NoopRecorder {
    fn record(&mut self, _event: &LifecycleEventFor<Configuration, P>) {}
}

/// Recorder retaining the complete owned event stream.
pub struct RecordingRecorder<Configuration, P: Problem> {
    events: Vec<LifecycleEventFor<Configuration, P>>,
}

impl<Configuration: Clone, P: Problem> Clone for RecordingRecorder<Configuration, P> {
    fn clone(&self) -> Self {
        Self {
            events: self.events.clone(),
        }
    }
}

impl<Configuration: PartialEq, P: Problem> PartialEq for RecordingRecorder<Configuration, P> {
    fn eq(&self, other: &Self) -> bool {
        self.events == other.events
    }
}

impl<Configuration: Eq, P: Problem> Eq for RecordingRecorder<Configuration, P> {}

impl<Configuration, P: Problem> Default for RecordingRecorder<Configuration, P> {
    fn default() -> Self {
        Self { events: Vec::new() }
    }
}

impl<Configuration, P: Problem> RecordingRecorder<Configuration, P> {
    /// Recorded events in engine order.
    pub fn events(&self) -> &[LifecycleEventFor<Configuration, P>] {
        &self.events
    }
}

impl<Configuration: Clone, P> EventRecorder<Configuration, P>
    for RecordingRecorder<Configuration, P>
where
    P: Problem,
    LifecycleEventFor<Configuration, P>: Clone,
{
    fn record(&mut self, event: &LifecycleEventFor<Configuration, P>) {
        self.events.push(event.clone());
    }
}

/// Terminal result's evaluated-state type alias.
pub type TerminalStateFor<P> = EvaluatedState<P>;
