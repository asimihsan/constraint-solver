// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use crate::error::RecorderError;
use crate::model::{
    RunEvidenceV2, RunStartEvidence, TerminalCause, TerminalEvidence, TransactionEvidence,
};
use crate::{EvaluationEvidence, ProposalEvidenceValidation};
use constraint_solver_lns::RngEvidence;

type OwnedEvent<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV> =
    EngineEvent<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV>;
type OwnedEvidence<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV> =
    RunEvidenceV2<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV>;

/// The owned event surface matching the kernel's private recorder transition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EngineEvent<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV> {
    /// Readable run-start event.
    Start(RunStartEvidence<Configuration, Inventory, S, Q, W>),
    /// One completed transaction event.
    Transaction(TransactionEvidence<A, C, S, Q, E, V, W, F, EV>),
    /// Terminal event emitted after the final transaction.
    Terminal(TerminalEventEvidence<A, C, S, E, W>),
}

/// Terminal data supplied by the engine-owned recorder call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerminalEventEvidence<A, C, S, E, W> {
    /// Typed terminal cause.
    pub cause: TerminalCause<A, C, S, E>,
    /// Number of charged iterations.
    pub iterations: u64,
    /// Remaining iteration budget.
    pub budget_remaining: u64,
    /// Terminal deterministic RNG replay evidence.
    pub rng: RngEvidence,
    /// Initial and final phase allowance vectors.
    pub phase_work: W,
}

/// Recorder boundary for the engine-owned `EventRecorder` API.
///
/// The future kernel adapter will implement its generic recorder trait by
/// projecting the kernel's typed lifecycle event into [`EngineEvent`]. This
/// crate deliberately does not duplicate that projection while the concurrent
/// kernel event types are still changing. It retains only complete owned
/// events and validates the stream at [`Self::finish`].
#[derive(Clone, Debug, Default)]
pub struct EventRecorder<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV> {
    #[expect(
        clippy::type_complexity,
        reason = "The retained event type mirrors the six readable run evidence parameters."
    )]
    events: Vec<OwnedEvent<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV>>,
    error: Option<RecorderError>,
}

impl<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV>
    EventRecorder<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV>
{
    /// Creates an empty recorder.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            events: Vec::new(),
            error: None,
        }
    }

    /// Records one complete engine event in emission order.
    #[expect(
        clippy::same_name_method,
        reason = "The owned recorder intentionally mirrors the kernel EventRecorder trait."
    )]
    #[expect(
        clippy::type_complexity,
        reason = "The retained event type mirrors the complete readable event surface."
    )]
    pub fn record(
        &mut self,
        event: OwnedEvent<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV>,
    ) {
        self.events.push(event);
    }

    pub(crate) fn record_error(&mut self, error: RecorderError) {
        if self.error.is_none() {
            self.error = Some(error);
        }
    }

    /// Finishes the retained stream into the sole supported v2 record.
    #[expect(
        clippy::type_complexity,
        reason = "The return type preserves every readable run evidence parameter."
    )]
    pub fn finish(
        self,
    ) -> Result<OwnedEvidence<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV>, RecorderError>
    where
        Configuration: Clone,
        Inventory: Clone,
        A: Clone + Eq,
        C: Clone + Eq,
        S: Clone + Eq,
        Q: Clone + Copy + Ord + Eq,
        E: Clone + Eq,
        V: Clone + Eq,
        F: Clone + Eq + ProposalEvidenceValidation,
        EV: Clone + Eq + EvaluationEvidence<Q>,
        W: Clone + Eq,
    {
        if let Some(error) = self.error {
            return Err(error);
        }
        let mut start = None;
        let mut transactions = Vec::new();
        let mut terminal = None;
        for event in self.events {
            match event {
                EngineEvent::Start(value) => {
                    if start.replace(value).is_some() {
                        return Err(RecorderError::DuplicateStart);
                    }
                }
                EngineEvent::Transaction(value) => {
                    if start.is_none() {
                        return Err(RecorderError::TransactionBeforeStart);
                    }
                    if terminal.is_some() {
                        return Err(RecorderError::TransactionAfterTerminal);
                    }
                    transactions.push(value);
                }
                EngineEvent::Terminal(value) => {
                    if start.is_none() {
                        return Err(RecorderError::TerminalBeforeStart);
                    }
                    if terminal.replace(value).is_some() {
                        return Err(RecorderError::DuplicateTerminal);
                    }
                }
            }
        }
        let start_record = start.ok_or(RecorderError::MissingStart)?;
        let terminal_record = terminal.ok_or(RecorderError::MissingTerminal)?;
        let current = transactions
            .iter()
            .rev()
            .map(|transaction| match &transaction.outcome {
                crate::TransactionOutcome::Decided { current, .. } => current.clone(),
                crate::TransactionOutcome::Passed { .. }
                | crate::TransactionOutcome::Exhausted { .. } => transaction.current.clone(),
            })
            .next()
            .unwrap_or_else(|| start_record.initial.clone());
        let transactions_count = u64::try_from(transactions.len())
            .map_err(|_overflow| RecorderError::TransactionCountOverflow)?;
        let record = RunEvidenceV2::from_parts(
            start_record,
            transactions,
            TerminalEvidence {
                cause: terminal_record.cause,
                iterations: terminal_record.iterations,
                transactions: transactions_count,
                current,
                budget_remaining: terminal_record.budget_remaining,
                rng: terminal_record.rng,
                phase_work: terminal_record.phase_work,
            },
        );
        record.validate().map_err(RecorderError::InvalidEvidence)?;
        Ok(record)
    }
}
