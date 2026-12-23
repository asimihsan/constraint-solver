// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use crate::proposal::{ProposalTerminalFacts, UnavailableCause};
use crate::search::{CandidateFacts, CandidateValidationError, Problem};
use crate::work::{PhaseWorkRemaining, PhaseWorkVector};

use super::{ActionOrdinal, CandidateOrdinal, IterationOrdinal, StateOrdinal, TransactionOrdinal};

#[path = "pass.rs"]
mod pass;
pub use pass::{MaterializedPass, PassedTransaction, PreMaterializationPass};

/// Why a proposer charged a transaction without installing a candidate.
///
/// This event vocabulary is owned by the lifecycle, not by the proposal
/// producer. Proposal implementations retain their typed terminal authority;
/// the engine projects it into this stable event classification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PassCause {
    /// A phase deliberately stopped after executing and retaining exact work.
    PhasePassed,
    /// A phase executed and reported a typed failure.
    PhaseFailed,
    /// A phase precondition was unavailable.
    PhaseUnavailable,
}

/// Why a proposer ended without a charged transaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExhaustionCause {
    /// The engine's phase allowances stopped the transaction.
    PhaseWorkExhausted,
    /// A phase reported work that exceeded or disagreed with its allowance.
    PhaseWorkAccountingRejected,
    /// Proposal protocol was rejected before a phase could begin.
    ProtocolRejected(crate::work::ProtocolRejection),
}

/// Exact key attached to one state occurrence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StateOccurrence<Key> {
    /// Occurrence position within the run.
    pub ordinal: StateOrdinal,
    /// Exact structural state key.
    pub key: Key,
}

impl<Key> StateOccurrence<Key> {
    pub(crate) const fn new(ordinal: StateOrdinal, key: Key) -> Self {
        Self { ordinal, key }
    }
}

/// Readable action/candidate evidence for one attempted candidate.
pub struct AttemptedCandidateEvidence<P: Problem> {
    /// Position in the sealed legal menu.
    pub action_ordinal: ActionOrdinal,
    /// Readable selected-action evidence.
    pub action: P::ActionEvidence,
    /// Position in this selected action's generated sequence.
    pub candidate_ordinal: CandidateOrdinal,
    /// Readable generated-candidate evidence.
    pub candidate: P::CandidateEvidence,
}

impl<P: Problem> Clone for AttemptedCandidateEvidence<P> {
    fn clone(&self) -> Self {
        Self {
            action_ordinal: self.action_ordinal,
            action: self.action.clone(),
            candidate_ordinal: self.candidate_ordinal,
            candidate: self.candidate.clone(),
        }
    }
}

impl<P: Problem> PartialEq for AttemptedCandidateEvidence<P> {
    fn eq(&self, other: &Self) -> bool {
        self.action_ordinal == other.action_ordinal
            && self.action == other.action
            && self.candidate_ordinal == other.candidate_ordinal
            && self.candidate == other.candidate
    }
}

impl<P: Problem> Eq for AttemptedCandidateEvidence<P> {}

/// Readable unavailable-action observation.
pub struct UnavailableActionEvidence<P: Problem> {
    /// Position in the sealed legal menu.
    pub action_ordinal: ActionOrdinal,
    /// Readable action evidence.
    pub action: P::ActionEvidence,
    /// Typed unavailability cause.
    pub cause: UnavailableCause,
}

impl<P: Problem> Clone for UnavailableActionEvidence<P> {
    fn clone(&self) -> Self {
        Self {
            action_ordinal: self.action_ordinal,
            action: self.action.clone(),
            cause: self.cause,
        }
    }
}

impl<P: Problem> PartialEq for UnavailableActionEvidence<P> {
    fn eq(&self, other: &Self) -> bool {
        self.action_ordinal == other.action_ordinal
            && self.action == other.action
            && self.cause == other.cause
    }
}

impl<P: Problem> Eq for UnavailableActionEvidence<P> {}

/// Acceptance classification for a fully evaluated candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AcceptanceOutcome {
    /// Candidate became both current and best.
    NewBest,
    /// Candidate improved current without improving best.
    ImprovedCurrent,
    /// Candidate was accepted without improving current.
    AcceptedNonImproving,
    /// Candidate was rejected.
    Rejected,
}

/// Evidence for a materialized, evaluated, and decided candidate.
pub struct CandidateDecisionEvidence<P: Problem> {
    /// Charged iteration occurrence.
    pub iteration: IterationOrdinal,
    /// Complete requested, realized, and changed candidate relations.
    pub candidate_facts: CandidateFacts<P>,
    /// The one authoritative evaluation of the materialized candidate.
    pub evaluation: P::Evaluation,
    /// Materialized candidate state occurrence.
    pub candidate_state: StateOccurrence<P::StateKey>,
    /// Candidate score.
    pub candidate_score: crate::Score<P>,
    /// Acceptance classification.
    pub acceptance: AcceptanceOutcome,
    /// Current occurrence after the decision.
    pub current: StateOccurrence<P::StateKey>,
    /// Current score after the decision.
    pub current_score: crate::Score<P>,
    /// Best score after the decision.
    pub best_score: crate::Score<P>,
}

impl<P: Problem> CandidateDecisionEvidence<P> {
    /// Selected-action and generated-candidate evidence owned by the facts.
    pub const fn attempted(&self) -> &crate::search::CandidateAttemptFacts<P> {
        self.candidate_facts.attempted()
    }
}

impl<P: Problem> Clone for CandidateDecisionEvidence<P> {
    fn clone(&self) -> Self {
        Self {
            iteration: self.iteration,
            candidate_facts: self.candidate_facts.clone(),
            evaluation: self.evaluation.clone(),
            candidate_state: self.candidate_state.clone(),
            candidate_score: self.candidate_score,
            acceptance: self.acceptance,
            current: self.current.clone(),
            current_score: self.current_score,
            best_score: self.best_score,
        }
    }
}

impl<P: Problem> PartialEq for CandidateDecisionEvidence<P> {
    fn eq(&self, other: &Self) -> bool {
        self.iteration == other.iteration
            && self.candidate_facts == other.candidate_facts
            && self.evaluation == other.evaluation
            && self.candidate_state == other.candidate_state
            && self.candidate_score == other.candidate_score
            && self.acceptance == other.acceptance
            && self.current == other.current
            && self.current_score == other.current_score
            && self.best_score == other.best_score
    }
}

impl<P: Problem> Eq for CandidateDecisionEvidence<P> {}

/// Complete evidence for a materialized candidate rejected by final validation.
pub struct FinalValidationFailure<P: Problem> {
    /// Complete requested, realized, and changed candidate relations.
    pub candidate_facts: CandidateFacts<P>,
    /// Engine-issued occurrence for the materialized candidate state.
    pub candidate_state: StateOccurrence<P::StateKey>,
    /// The one authoritative evaluation of the materialized candidate.
    pub evaluation: P::Evaluation,
    /// Exact problem-owned final-validation failure.
    pub error: P::FinalValidationError,
}

impl<P: Problem> Clone for FinalValidationFailure<P> {
    fn clone(&self) -> Self {
        Self {
            candidate_facts: self.candidate_facts.clone(),
            candidate_state: self.candidate_state.clone(),
            evaluation: self.evaluation.clone(),
            error: self.error.clone(),
        }
    }
}

impl<P: Problem> PartialEq for FinalValidationFailure<P> {
    fn eq(&self, other: &Self) -> bool {
        self.candidate_facts == other.candidate_facts
            && self.candidate_state == other.candidate_state
            && self.evaluation == other.evaluation
            && self.error == other.error
    }
}

impl<P: Problem> Eq for FinalValidationFailure<P> {}

/// Evidence for an uncharged exhausted transaction.
pub struct ExhaustedTransaction<P: Problem> {
    /// Typed exhaustion details.
    pub cause: ExhaustedCause<P>,
}

impl<P: Problem> Clone for ExhaustedTransaction<P> {
    fn clone(&self) -> Self {
        Self {
            cause: self.cause.clone(),
        }
    }
}

impl<P: Problem> PartialEq for ExhaustedTransaction<P> {
    fn eq(&self, other: &Self) -> bool {
        self.cause == other.cause
    }
}

impl<P: Problem> Eq for ExhaustedTransaction<P> {}

/// Exhaustion is either warranted proposer exhaustion or an invalid submission.
pub enum ExhaustedCause<P: Problem> {
    /// Permanent proposer exhaustion.
    Proposer(ExhaustionCause),
    /// Problem-owned candidate agreement failure.
    InvalidCandidateSubmission(InvalidCandidateSubmission<P>),
}

impl<P: Problem> Clone for ExhaustedCause<P> {
    fn clone(&self) -> Self {
        match self {
            Self::Proposer(cause) => Self::Proposer(*cause),
            Self::InvalidCandidateSubmission(invalid) => {
                Self::InvalidCandidateSubmission(invalid.clone())
            }
        }
    }
}

impl<P: Problem> PartialEq for ExhaustedCause<P> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Proposer(left), Self::Proposer(right)) => left == right,
            (Self::InvalidCandidateSubmission(left), Self::InvalidCandidateSubmission(right)) => {
                left == right
            }
            (Self::Proposer(_), Self::InvalidCandidateSubmission(_))
            | (Self::InvalidCandidateSubmission(_), Self::Proposer(_)) => false,
        }
    }
}

impl<P: Problem> Eq for ExhaustedCause<P> {}

/// Complete operands for an invalid candidate submission.
pub struct InvalidCandidateSubmission<P: Problem> {
    /// Current state occurrence against which the action was selected.
    pub current: StateOccurrence<P::StateKey>,
    /// Selected-action and generated-candidate evidence.
    pub attempted: AttemptedCandidateEvidence<P>,
    /// Submitted state's exact structural key.
    pub submitted_state_key: P::StateKey,
    /// Problem-owned agreement diagnosis.
    pub error: CandidateValidationError<P>,
}

impl<P: Problem> Clone for InvalidCandidateSubmission<P> {
    fn clone(&self) -> Self {
        Self {
            current: self.current.clone(),
            attempted: self.attempted.clone(),
            submitted_state_key: self.submitted_state_key.clone(),
            error: self.error.clone(),
        }
    }
}

impl<P: Problem> PartialEq for InvalidCandidateSubmission<P> {
    fn eq(&self, other: &Self) -> bool {
        self.current == other.current
            && self.attempted == other.attempted
            && self.submitted_state_key == other.submitted_state_key
            && self.error == other.error
    }
}

impl<P: Problem> Eq for InvalidCandidateSubmission<P> {}

/// Run-ending contract violation.
pub enum ContractViolation<P: Problem> {
    /// Candidate evidence and submitted state disagreed.
    InvalidCandidateSubmission(InvalidCandidateSubmission<P>),
    /// A consuming proposal transition rejected its structural operands.
    ProposalProtocol(crate::work::ProtocolRejection),
}

impl<P: Problem> Clone for ContractViolation<P> {
    fn clone(&self) -> Self {
        match self {
            Self::InvalidCandidateSubmission(invalid) => {
                Self::InvalidCandidateSubmission(invalid.clone())
            }
            Self::ProposalProtocol(cause) => Self::ProposalProtocol(*cause),
        }
    }
}

impl<P: Problem> PartialEq for ContractViolation<P> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::InvalidCandidateSubmission(left), Self::InvalidCandidateSubmission(right)) => {
                left == right
            }
            (Self::ProposalProtocol(left), Self::ProposalProtocol(right)) => left == right,
            (Self::InvalidCandidateSubmission(_), Self::ProposalProtocol(_))
            | (Self::ProposalProtocol(_), Self::InvalidCandidateSubmission(_)) => false,
        }
    }
}

impl<P: Problem> Eq for ContractViolation<P> {}

/// Mutually exclusive completed transaction outcome.
pub enum TransactionOutcome<P: Problem> {
    /// Candidate was materialized, evaluated, and decided.
    Decided(CandidateDecisionEvidence<P>),
    /// Charged work produced no candidate.
    Passed(PassedTransaction<P>),
    /// Scanning ended without a valid candidate and was not charged.
    Exhausted(ExhaustedTransaction<P>),
}

impl<P: Problem> Clone for TransactionOutcome<P> {
    fn clone(&self) -> Self {
        match self {
            Self::Decided(decided) => Self::Decided(decided.clone()),
            Self::Passed(passed) => Self::Passed(passed.clone()),
            Self::Exhausted(exhausted) => Self::Exhausted(exhausted.clone()),
        }
    }
}

impl<P: Problem> PartialEq for TransactionOutcome<P> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Decided(left), Self::Decided(right)) => left == right,
            (Self::Passed(left), Self::Passed(right)) => left == right,
            (Self::Exhausted(left), Self::Exhausted(right)) => left == right,
            (Self::Decided(_), Self::Passed(_) | Self::Exhausted(_))
            | (Self::Passed(_), Self::Decided(_) | Self::Exhausted(_))
            | (Self::Exhausted(_), Self::Decided(_) | Self::Passed(_)) => false,
        }
    }
}

impl<P: Problem> Eq for TransactionOutcome<P> {}

/// Exactly one engine-owned record for one proposer call.
pub struct TransactionEvent<P: Problem> {
    /// Proposer-call occurrence.
    pub transaction: TransactionOrdinal,
    /// Exact current state at transaction start.
    pub started_from: StateOccurrence<P::StateKey>,
    /// Readable inventory to which this transaction was bound.
    pub inventory: Arc<P::Inventory>,
    /// Every action observed unavailable while scanning.
    pub unavailable: Vec<UnavailableActionEvidence<P>>,
    /// Selected portfolio operator, absent for direct sources and pre-selection stops.
    pub selected_operator: Option<crate::portfolio::SelectedOperatorEvidence>,
    /// One exhaustive outcome.
    pub outcome: TransactionOutcome<P>,
    /// Complete phase receipt when execution reached a normal stop.
    pub phase_work: Option<PhaseWorkVector<P::Work>>,
    /// Lossless proposal terminal or accounting evidence when proposal work
    /// stopped before a normal completed receipt was available.
    pub terminal: Option<ProposalTerminalFacts<P>>,
    /// Exact allowance vector restored to the engine after this transaction.
    pub remaining: PhaseWorkRemaining<P::Work>,
}

impl<P: Problem> Clone for TransactionEvent<P> {
    fn clone(&self) -> Self {
        Self {
            transaction: self.transaction,
            started_from: self.started_from.clone(),
            inventory: Arc::clone(&self.inventory),
            unavailable: self.unavailable.clone(),
            selected_operator: self.selected_operator.clone(),
            outcome: self.outcome.clone(),
            phase_work: self.phase_work.clone(),
            terminal: self.terminal.clone(),
            remaining: self.remaining.clone(),
        }
    }
}

impl<P: Problem> PartialEq for TransactionEvent<P> {
    fn eq(&self, other: &Self) -> bool {
        self.transaction == other.transaction
            && self.started_from == other.started_from
            && self.inventory == other.inventory
            && self.unavailable == other.unavailable
            && self.selected_operator == other.selected_operator
            && self.outcome == other.outcome
            && self.phase_work == other.phase_work
            && self.terminal == other.terminal
            && self.remaining == other.remaining
    }
}

impl<P: Problem> Eq for TransactionEvent<P> {}
