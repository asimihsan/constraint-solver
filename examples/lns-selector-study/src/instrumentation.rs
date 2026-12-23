// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Bounded-memory instrumentation for one selector-study run.

use constraint_solver_lns::{
    EventRecorder, LifecycleEvent, Problem, Repair, RepairResult, RepairSelection,
    TransactionOutcome,
};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// A cloneable handle to the exact count of candidate proposals that were no-ops.
#[derive(Clone, Debug, Default)]
pub struct NoopMeter(Arc<AtomicU64>);
impl NoopMeter {
    /// A fresh meter at zero.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Candidate proposals equal to the current state so far.
    #[must_use]
    pub fn noops(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
    fn record(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// A repair decorator that counts exact candidate-state no-ops.
pub struct CountNoops<R> {
    inner: R,
    meter: NoopMeter,
}
impl<R> CountNoops<R> {
    /// Wraps `inner`, recording candidate no-ops in `meter`.
    #[must_use]
    pub const fn new(inner: R, meter: NoopMeter) -> Self {
        Self { inner, meter }
    }
}
impl<P, R> Repair<P> for CountNoops<R>
where
    P: Problem,
    P::State: PartialEq,
    R: Repair<P>,
{
    type Workspace = R::Workspace;
    fn new_workspace(&self) -> Self::Workspace {
        self.inner.new_workspace()
    }
    fn select<'menu>(
        &self,
        context: constraint_solver_lns::SelectionContext<'menu, '_, P>,
        workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, P>
    where
        P::ActionEvidence: 'menu,
    {
        self.inner.select(context, workspace)
    }
    fn repair(
        &self,
        context: constraint_solver_lns::RepairContext<'_, P>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<P> {
        let current = context.current;
        let proposal = self.inner.repair(context, workspace);
        if matches!(&proposal, RepairResult::Candidate { materialized, .. } if materialized.state == *current.state())
        {
            self.meter.record();
        }
        proposal
    }
}

/// Streaming lifecycle counts for one run.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StudySink {
    starts: u64,
    decided: u64,
    passes: u64,
    target_iteration: Option<u64>,
}
impl StudySink {
    /// Run-start records observed.
    #[must_use]
    pub const fn starts(&self) -> u64 {
        self.starts
    }
    /// Decided iteration records observed.
    #[must_use]
    pub const fn decided(&self) -> u64 {
        self.decided
    }
    /// Passed iteration records observed.
    #[must_use]
    pub const fn passes(&self) -> u64 {
        self.passes
    }
    /// Initial-state plus candidate evaluations.
    #[must_use]
    pub const fn evaluations(&self) -> u64 {
        self.starts.saturating_add(self.decided)
    }
    /// First iteration whose best score was feasible.
    #[must_use]
    pub const fn target_iteration(&self) -> Option<u64> {
        self.target_iteration
    }
}
impl<Configuration, P: Problem> EventRecorder<Configuration, P> for StudySink {
    fn record(&mut self, event: &LifecycleEvent<Configuration, P>) {
        match event {
            LifecycleEvent::Start(start) => {
                self.starts = self.starts.saturating_add(1);
                if self.target_iteration.is_none() && start.initial_score.violations().get() == 0 {
                    self.target_iteration = Some(0);
                }
            }
            LifecycleEvent::Transaction(transaction) => match &transaction.outcome {
                TransactionOutcome::Passed(_) => self.passes = self.passes.saturating_add(1),
                TransactionOutcome::Decided(decision) => {
                    self.decided = self.decided.saturating_add(1);
                    if self.target_iteration.is_none()
                        && decision.best_score.violations().get() == 0
                    {
                        self.target_iteration = Some(decision.iteration.get().saturating_add(1));
                    }
                }
                TransactionOutcome::Exhausted(_) => {}
            },
            LifecycleEvent::Terminal(_) => {}
        }
    }
}

#[cfg(test)]
#[path = "instrumentation/tests.rs"]
mod tests;
