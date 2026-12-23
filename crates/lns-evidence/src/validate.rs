// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use crate::EvaluationEvidence;
use crate::error::ValidationError;
use crate::model::{
    DecisionOutcome, ExhaustionCause, RunEvidenceV2, StateEvidence, TerminalCause,
    TransactionOutcome,
};
use crate::proposal_model::ProposalEvidenceValidation;
use crate::work_validation::{WorkValidationError, WorkValidationPolicy};
use crate::{IterationOrdinal, StateOrdinal, TransactionOrdinal};
use constraint_solver_lns::acceptance::AcceptanceReplay;
use constraint_solver_lns::{
    AcceptanceOutcome, DeterministicRng, ReproducibleRng as _, RngEvidence,
};
use serde::{Deserialize, Deserializer};

mod helpers;
#[path = "validate/portfolio.rs"]
mod portfolio;
use helpers::{
    check_candidate_action, check_candidate_state, check_iteration, validate_rng_endpoints,
};

struct ValidationProgress<S> {
    expected_iterations: u64,
    expected_transactions: u64,
    current: StateEvidence<S>,
    since_best: u64,
    best_is_feasible: bool,
}

struct ValidationState<S, Q> {
    expected_transaction: TransactionOrdinal,
    expected_iteration: IterationOrdinal,
    next_state: StateOrdinal,
    current: StateEvidence<S>,
    acceptance: AcceptanceReplay<Q>,
    last_best_iteration: u64,
    portfolio: Option<Vec<String>>,
    selection_rng: RngEvidence,
    selection_draws: u128,
}

type EvidenceTransactions<A, C, S, Q, E, V, W, F, EV> =
    Vec<crate::TransactionEvidence<A, C, S, Q, E, V, W, F, EV>>;
type EvidenceTransactionSlice<A, C, S, Q, E, V, W, F, EV> =
    [crate::TransactionEvidence<A, C, S, Q, E, V, W, F, EV>];
type StrictDecode<T, E, D> = Result<Result<T, WorkValidationError<E>>, D>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRunEvidenceV2<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV> {
    start: crate::RunStartEvidence<Configuration, Inventory, S, Q, W>,
    transactions: EvidenceTransactions<A, C, S, Q, E, V, W, F, EV>,
    terminal: crate::TerminalEvidence<A, C, S, E, W>,
}

impl<Configuration, Inventory, A, C, S, Q, E, V, W, F, EV>
    RunEvidenceV2<Configuration, Inventory, A, C, S, Q, E, W, V, F, EV>
where
    A: Clone + Eq,
    C: Clone + Eq,
    S: Clone + Eq,
    Q: Copy + Ord + Eq,
    E: Clone + Eq,
    V: Eq,
    W: Eq,
    F: Eq + ProposalEvidenceValidation,
    EV: Eq + EvaluationEvidence<Q>,
{
    /// Constructs a record only after applying the complete structural
    /// validation contract.
    pub fn try_new(
        start: crate::RunStartEvidence<Configuration, Inventory, S, Q, W>,
        transactions: EvidenceTransactions<A, C, S, Q, E, V, W, F, EV>,
        terminal: crate::TerminalEvidence<A, C, S, E, W>,
    ) -> Result<Self, ValidationError> {
        let evidence = Self::from_parts(start, transactions, terminal);
        evidence.validate()?;
        Ok(evidence)
    }

    /// Constructs a record and applies the typed work policy before returning
    /// it. This is the strict constructor for callers that already own the
    /// projected work policy; [`RunEvidenceV2::try_new`] remains the ordinary
    /// stream-structure constructor.
    pub fn try_new_with_work<P>(
        start: crate::RunStartEvidence<Configuration, Inventory, S, Q, W>,
        transactions: EvidenceTransactions<A, C, S, Q, E, V, W, F, EV>,
        terminal: crate::TerminalEvidence<A, C, S, E, W>,
        policy: &P,
    ) -> Result<Self, WorkValidationError<P::Error>>
    where
        P: WorkValidationPolicy<A, C, S, Q, E, V, W, F, EV>,
        A: Eq,
        C: Eq,
        S: Clone + Eq,
        Q: Copy + Ord + Eq,
        E: Eq,
        V: Eq,
        W: Eq,
        F: Eq + ProposalEvidenceValidation,
        EV: Eq + EvaluationEvidence<Q>,
    {
        let evidence = Self::from_parts(start, transactions, terminal);
        evidence.validate_with_work(policy)?;
        Ok(evidence)
    }

    /// Validates event order, state occurrence flow, action/candidate binding,
    /// and terminal totals without reconstructing any external authority.
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_rng_endpoints(&self.start().rng, &self.terminal().rng)?;
        if self.start().initial.ordinal != StateOrdinal::new(0) {
            return Err(ValidationError::InitialStateOrdinal {
                observed: self.start().initial.ordinal,
            });
        }

        let progress = self.validate_transactions()?;
        let expected_iterations = progress.expected_iterations;
        let expected_transactions = progress.expected_transactions;
        if self.terminal().iterations != expected_iterations
            || self.terminal().transactions != expected_transactions
        {
            return Err(ValidationError::TerminalTotals {
                expected_iterations,
                observed_iterations: self.terminal().iterations,
                expected_transactions,
                observed_transactions: self.terminal().transactions,
            });
        }
        if self.terminal().current != progress.current {
            return Err(ValidationError::TerminalStateMismatch);
        }
        let expected_budget_remaining = self
            .start()
            .budget_iterations
            .checked_sub(expected_iterations)
            .ok_or_else(|| ValidationError::BudgetMismatch {
                expected: 0,
                observed: self.terminal().budget_remaining,
            })?;
        if self.terminal().budget_remaining != expected_budget_remaining {
            return Err(ValidationError::BudgetMismatch {
                expected: expected_budget_remaining,
                observed: self.terminal().budget_remaining,
            });
        }
        check_terminal_cause(
            self.transactions(),
            &self.terminal().cause,
            self.terminal().budget_remaining,
            progress.since_best,
            progress.best_is_feasible,
        )?;
        Ok(())
    }

    /// Validates ordinary stream structure and then runs the supplied typed
    /// work policy across start, every transaction, and terminal.
    ///
    /// This method is intentionally explicit: deserializing an arbitrary
    /// `W` cannot discover the phase arithmetic or the domain's first-blocker
    /// semantics. Consumers should call it with the same policy that owns
    /// their projected work wire model.
    pub fn validate_with_work<P>(&self, policy: &P) -> Result<(), WorkValidationError<P::Error>>
    where
        P: WorkValidationPolicy<A, C, S, Q, E, V, W, F, EV>,
        A: Eq,
        C: Eq,
        S: Clone + Eq,
        Q: Copy + Ord + Eq,
        E: Eq,
        W: Eq,
    {
        self.validate().map_err(WorkValidationError::Structural)?;
        let mut state = policy
            .start(&self.start().phase_work)
            .map_err(WorkValidationError::Start)?;
        for transaction in self.transactions() {
            policy
                .transaction(&mut state, transaction)
                .map_err(|error| WorkValidationError::Transaction {
                    transaction: transaction.transaction.get(),
                    error,
                })?;
        }
        policy
            .terminal(&state, self.terminal())
            .map_err(WorkValidationError::Terminal)
    }

    /// Decodes a readable record with an explicit typed work policy.
    ///
    /// Serde cannot supply a policy through the ordinary `Deserialize` trait,
    /// so `RunEvidenceV2` deliberately has no direct implementation. The
    /// outer result reports malformed JSON; the inner result reports ordinary
    /// stream or typed work validation.
    pub fn deserialize_with_work<'de, D, P>(
        deserializer: D,
        policy: &P,
    ) -> StrictDecode<Self, P::Error, D::Error>
    where
        D: Deserializer<'de>,
        P: WorkValidationPolicy<A, C, S, Q, E, V, W, F, EV>,
        Configuration: Deserialize<'de>,
        Inventory: Deserialize<'de>,
        A: Deserialize<'de> + Eq,
        C: Deserialize<'de> + Eq,
        S: Deserialize<'de> + Clone + Eq,
        Q: Deserialize<'de> + Copy + Ord + Eq,
        E: Deserialize<'de> + Eq,
        V: Deserialize<'de> + Eq,
        W: Deserialize<'de> + Eq,
        F: Deserialize<'de> + Eq,
        EV: Deserialize<'de> + Eq,
    {
        let raw = RawRunEvidenceV2::deserialize(deserializer)?;
        let evidence = Self::from_parts(raw.start, raw.transactions, raw.terminal);
        Ok(evidence.validate_with_work(policy).map(|()| evidence))
    }

    fn validate_transactions(&self) -> Result<ValidationProgress<S>, ValidationError> {
        let selection_rng = DeterministicRng::from_evidence(&self.start().rng)
            .map_err(|_rng_error| ValidationError::InvalidStartRngEvidence)?
            .fork("portfolio-selection")
            .evidence();
        let mut state = ValidationState {
            expected_transaction: TransactionOrdinal::new(0),
            expected_iteration: IterationOrdinal::new(0),
            next_state: StateOrdinal::new(1),
            current: self.start().initial.clone(),
            acceptance: AcceptanceReplay::new(
                &self.start().acceptance.to_kernel(),
                self.start().initial_score,
            ),
            last_best_iteration: 0,
            portfolio: None,
            selection_rng,
            selection_draws: 0,
        };

        for (transaction_index, transaction) in self.transactions().iter().enumerate() {
            self.validate_transaction(transaction_index, transaction, &mut state)?;
        }
        Ok(ValidationProgress {
            expected_iterations: state.expected_iteration.get(),
            expected_transactions: state.expected_transaction.get(),
            current: state.current,
            since_best: state
                .expected_iteration
                .get()
                .saturating_sub(state.last_best_iteration),
            best_is_feasible: state.acceptance.best_score().violations().is_feasible(),
        })
    }

    fn validate_transaction(
        &self,
        transaction_index: usize,
        transaction: &crate::TransactionEvidence<A, C, S, Q, E, V, W, F, EV>,
        state: &mut ValidationState<S, Q>,
    ) -> Result<(), ValidationError> {
        if transaction.transaction != state.expected_transaction {
            return Err(ValidationError::TransactionOrdinal {
                expected: state.expected_transaction,
                observed: transaction.transaction,
            });
        }
        state.expected_transaction = TransactionOrdinal::new(state.expected_transaction.get() + 1);
        if transaction.current != state.current {
            return Err(ValidationError::CurrentStateMismatch);
        }
        portfolio::validate_selected_operator(transaction.selected_operator.as_ref(), state)?;
        match &transaction.outcome {
            TransactionOutcome::Decided {
                iteration,
                action,
                candidate,
                state: candidate_state,
                current: candidate_current,
                current_score,
                candidate_score,
                best_score,
                outcome,
                candidate_facts,
                evaluation,
            } => {
                candidate_facts
                    .validate_proposal()
                    .map_err(|_validation_error| ValidationError::CandidateFactsMismatch)?;
                if !evaluation.agrees_with_score(candidate_score) {
                    return Err(ValidationError::EvaluationMismatch);
                }
                check_iteration(&mut state.expected_iteration, *iteration)?;
                check_candidate_action(action.ordinal, candidate.action)?;
                check_candidate_state(&mut state.next_state, candidate_state)?;
                let replayed = state.acceptance.observe(*candidate_score);
                let expected_outcome = decision_outcome(replayed);
                if expected_outcome != *outcome {
                    return Err(ValidationError::AcceptanceOutcomeMismatch {
                        expected: expected_outcome,
                        observed: *outcome,
                    });
                }
                if matches!(outcome, DecisionOutcome::NewBest) {
                    state.last_best_iteration = state.expected_iteration.get();
                }
                if state.acceptance.best_score() != *best_score {
                    return Err(ValidationError::BestScoreMismatch);
                }
                if state.acceptance.current_score() != *current_score {
                    return Err(ValidationError::CurrentScoreMismatch);
                }
                if matches!(outcome, DecisionOutcome::Rejected) {
                    if *candidate_current != transaction.current {
                        return Err(ValidationError::CurrentStateMismatch);
                    }
                } else {
                    if *candidate_current != *candidate_state {
                        return Err(ValidationError::CurrentStateMismatch);
                    }
                    state.current = candidate_current.clone();
                }
            }
            TransactionOutcome::Passed {
                iteration,
                attempted,
                final_validation_failure,
                ..
            } => {
                if let Some(failure) = final_validation_failure {
                    check_candidate_action(
                        failure.attempted.action.ordinal,
                        failure.attempted.candidate.action,
                    )?;
                    failure
                        .candidate_facts
                        .validate_proposal()
                        .map_err(|_validation_error| ValidationError::CandidateFactsMismatch)?;
                    if !failure
                        .evaluation
                        .agrees_with_score(&failure.candidate_score)
                    {
                        return Err(ValidationError::EvaluationMismatch);
                    }
                    check_candidate_state(&mut state.next_state, &failure.candidate_state)?;
                }
                check_iteration(&mut state.expected_iteration, *iteration)?;
                if let Some(attempt) = attempted {
                    check_candidate_action(attempt.action.ordinal, attempt.candidate.action)?;
                }
            }
            TransactionOutcome::Exhausted { .. } => {
                if transaction_index + 1 != self.transactions().len() {
                    return Err(ValidationError::NonFinalExhaustion);
                }
            }
        }
        Ok(())
    }
}

fn decision_outcome(value: AcceptanceOutcome) -> DecisionOutcome {
    match value {
        AcceptanceOutcome::NewBest => DecisionOutcome::NewBest,
        AcceptanceOutcome::ImprovedCurrent => DecisionOutcome::ImprovedCurrent,
        AcceptanceOutcome::AcceptedNonImproving => DecisionOutcome::AcceptedNonImproving,
        AcceptanceOutcome::Rejected => DecisionOutcome::Rejected,
    }
}

fn check_terminal_cause<
    A: Eq + Clone,
    C: Eq + Clone,
    S: Eq + Clone,
    Q,
    E: Eq + Clone,
    V,
    W,
    F,
    EV,
>(
    transactions: &EvidenceTransactionSlice<A, C, S, Q, E, V, W, F, EV>,
    terminal: &TerminalCause<A, C, S, E>,
    budget_remaining: u64,
    expected_since_best: u64,
    best_is_feasible: bool,
) -> Result<(), ValidationError> {
    if matches!(terminal, TerminalCause::FeasibilityReached { .. }) && !best_is_feasible {
        return Err(ValidationError::FeasibilityMismatch);
    }
    let Some(last) = transactions.last() else {
        return if matches!(
            terminal,
            TerminalCause::ContractViolation { .. } | TerminalCause::ProposalProtocol { .. }
        ) {
            Err(ValidationError::TerminalCauseMismatch)
        } else {
            Ok(())
        };
    };

    match (&last.outcome, terminal) {
        (
            TransactionOutcome::Exhausted {
                cause: ExhaustionCause::PhaseWorkExhausted,
            },
            TerminalCause::PhaseWorkExhausted { remaining },
        ) if *remaining == budget_remaining => Ok(()),
        (
            TransactionOutcome::Exhausted {
                cause: ExhaustionCause::PhaseWorkAccountingRejected,
            },
            TerminalCause::PhaseWorkAccountingRejected { remaining },
        ) if *remaining == budget_remaining => Ok(()),
        (
            TransactionOutcome::Exhausted {
                cause: ExhaustionCause::ProtocolRejected(protocol),
            },
            TerminalCause::ProposalProtocol {
                cause: terminal_protocol,
            },
        ) if protocol == terminal_protocol => Ok(()),
        (
            TransactionOutcome::Exhausted {
                cause:
                    ExhaustionCause::InvalidCandidateSubmission {
                        current,
                        action,
                        candidate,
                        submitted_state,
                        error,
                    },
            },
            TerminalCause::ContractViolation {
                current: terminal_current,
                action: terminal_action,
                candidate: terminal_candidate,
                submitted_state: terminal_state,
                error: terminal_error,
            },
        ) if current.clone() == terminal_current.clone()
            && action.clone() == terminal_action.clone()
            && candidate.clone() == terminal_candidate.clone()
            && submitted_state == terminal_state
            && error.clone() == terminal_error.clone() =>
        {
            Ok(())
        }
        (TransactionOutcome::Exhausted { .. }, _) => Err(ValidationError::TerminalCauseMismatch),
        (_, TerminalCause::ContractViolation { .. } | TerminalCause::ProposalProtocol { .. }) => {
            Err(ValidationError::TerminalCauseMismatch)
        }
        (_, TerminalCause::BudgetExhausted) if budget_remaining != 0 => {
            Err(ValidationError::TerminalCauseMismatch)
        }
        (
            _,
            TerminalCause::Abandoned { remaining }
            | TerminalCause::FeasibilityReached { remaining }
            | TerminalCause::TargetReached { remaining }
            | TerminalCause::Stagnated { remaining, .. }
            | TerminalCause::PhaseWorkExhausted { remaining }
            | TerminalCause::PhaseWorkAccountingRejected { remaining },
        ) if *remaining != budget_remaining => Err(ValidationError::TerminalCauseMismatch),
        (_, TerminalCause::Stagnated { since_best, .. }) if *since_best != expected_since_best => {
            Err(ValidationError::StagnationMismatch {
                expected: expected_since_best,
                observed: *since_best,
            })
        }
        _ => Ok(()),
    }
}
