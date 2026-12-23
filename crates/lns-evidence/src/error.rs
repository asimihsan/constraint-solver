// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use crate::{
    ActionOrdinal, DecisionOutcome, InvalidEvidenceHistoryLength, IterationOrdinal, StateOrdinal,
    TransactionOrdinal,
};

/// A malformed or internally inconsistent evidence record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ValidationError {
    /// The initial state did not use ordinal zero.
    InitialStateOrdinal {
        /// Observed initial ordinal.
        observed: StateOrdinal,
    },
    /// A transaction ordinal was missing or reordered.
    TransactionOrdinal {
        /// Required ordinal.
        expected: TransactionOrdinal,
        /// Observed ordinal.
        observed: TransactionOrdinal,
    },
    /// A charged iteration ordinal was missing or reordered.
    IterationOrdinal {
        /// Required ordinal.
        expected: IterationOrdinal,
        /// Observed ordinal.
        observed: IterationOrdinal,
    },
    /// A materialized state ordinal was missing or reordered.
    CandidateStateOrdinal {
        /// Required ordinal.
        expected: StateOrdinal,
        /// Observed ordinal.
        observed: StateOrdinal,
    },
    /// A transaction state did not match the preceding current state.
    CurrentStateMismatch,
    /// Selected operator declaration was empty.
    SelectedPortfolioEmpty,
    /// A portfolio declaration contained an empty operator name.
    SelectedOperatorNameEmpty {
        /// Position of the empty name in the declaration.
        ordinal: u32,
    },
    /// A portfolio declaration repeated one readable operator name.
    SelectedPortfolioDuplicateName {
        /// Repeated readable operator name.
        name: String,
        /// Position of the first occurrence.
        first_ordinal: u32,
        /// Position of the repeated occurrence.
        duplicate_ordinal: u32,
    },
    /// Selected ordinal was outside the readable portfolio declaration.
    SelectedOperatorOrdinal {
        /// Observed selected ordinal.
        ordinal: u32,
        /// Number of declared operators.
        operator_count: usize,
    },
    /// Selected name disagreed with the declared ordinal.
    SelectedOperatorName {
        /// Name declared at the ordinal.
        expected: String,
        /// Name carried by selected attribution.
        observed: String,
    },
    /// Portfolio declaration changed within one engine run.
    SelectedPortfolioMismatch,
    /// Singleton/multi-member selection carried the wrong RNG presence.
    SelectedOperatorRngPresence,
    /// Selected operator RNG did not use the run's portfolio-selection child.
    SelectedOperatorRngStream,
    /// Selected operator child-stream draw position did not advance.
    SelectedOperatorRngDraw {
        /// Previous retained child-stream position.
        previous: u128,
        /// Observed position for this selection.
        observed: u128,
    },
    /// Candidate evidence named a different action than its action record.
    CandidateActionMismatch {
        /// Action record ordinal.
        action: ActionOrdinal,
        /// Candidate evidence action ordinal.
        candidate_action: ActionOrdinal,
    },
    /// Candidate relations or retained changed values were structurally invalid.
    CandidateFactsMismatch,
    /// The projected authoritative evaluation disagreed with its score.
    EvaluationMismatch,
    /// The terminal cause did not agree with the final transaction outcome.
    TerminalCauseMismatch,
    /// An exhausted transaction was followed by another transaction.
    NonFinalExhaustion,
    /// The terminal remaining budget did not conserve the run budget.
    BudgetMismatch {
        /// Run budget minus charged iterations.
        expected: u64,
        /// Terminal-reported remaining budget.
        observed: u64,
    },
    /// Terminal iteration or transaction totals were inconsistent.
    TerminalTotals {
        /// Count derived from the stream.
        expected_iterations: u64,
        /// Count reported by the terminal event.
        observed_iterations: u64,
        /// Transaction count derived from the stream.
        expected_transactions: u64,
        /// Transaction count reported by the terminal event.
        observed_transactions: u64,
    },
    /// Terminal current state did not match the folded stream state.
    TerminalStateMismatch,
    /// Acceptance replay classified a candidate differently.
    AcceptanceOutcomeMismatch {
        /// Classification produced by the kernel replay.
        expected: DecisionOutcome,
        /// Classification recorded in the evidence.
        observed: DecisionOutcome,
    },
    /// Acceptance replay produced a different best score.
    BestScoreMismatch,
    /// An accepted candidate did not become the replayed current score.
    CurrentScoreMismatch,
    /// A feasibility terminal disagreed with the replayed best score.
    FeasibilityMismatch,
    /// Start RNG evidence could not be reconstructed by the RNG authority.
    InvalidStartRngEvidence,
    /// Terminal RNG evidence could not be reconstructed by the RNG authority.
    InvalidTerminalRngEvidence,
    /// Start and terminal RNG evidence name different streams.
    RngStreamMismatch,
    /// Terminal RNG position preceded the recorded start position.
    RngDrawRegression {
        /// Start stream position.
        start: u128,
        /// Terminal stream position.
        terminal: u128,
    },
    /// Stagnation terminal did not match replayed promotion history.
    StagnationMismatch {
        /// Iterations since the last replayed new best.
        expected: u64,
        /// Terminal-reported value.
        observed: u64,
    },
}

/// A recorder lifecycle error, kept distinct from evidence validation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecorderError {
    /// A kernel policy could not be represented within evidence resource limits.
    InvalidAcceptanceHistory(InvalidEvidenceHistoryLength),
    /// More than one start event was recorded.
    DuplicateStart,
    /// More than one terminal event was recorded.
    DuplicateTerminal,
    /// A transaction arrived after terminal emission.
    TransactionAfterTerminal,
    /// A transaction arrived before the start event.
    TransactionBeforeStart,
    /// A terminal event arrived before the start event.
    TerminalBeforeStart,
    /// No start event was recorded.
    MissingStart,
    /// No terminal event was recorded.
    MissingTerminal,
    /// The retained stream failed structural validation.
    InvalidEvidence(ValidationError),
    /// The retained transaction count cannot be represented on the wire.
    TransactionCountOverflow,
}

/// Errors returned by public evidence operations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EvidenceError {
    /// Recorder lifecycle failure.
    Recorder(RecorderError),
    /// Standalone evidence validation failure.
    Validation(ValidationError),
}

#[expect(
    clippy::renamed_function_params,
    clippy::use_debug,
    reason = "These errors expose their complete typed diagnostic without a second string authority."
)]
impl core::fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "invalid LNS v2 evidence: {self:?}")
    }
}

impl std::error::Error for ValidationError {}

#[expect(
    clippy::renamed_function_params,
    clippy::use_debug,
    reason = "These errors expose their complete typed diagnostic without a second string authority."
)]
impl core::fmt::Display for RecorderError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "invalid LNS v2 recorder stream: {self:?}")
    }
}

impl std::error::Error for RecorderError {}

#[expect(
    clippy::renamed_function_params,
    clippy::use_debug,
    reason = "These errors expose their complete typed diagnostic without a second string authority."
)]
impl core::fmt::Display for EvidenceError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(formatter, "LNS v2 evidence operation failed: {self:?}")
    }
}

impl std::error::Error for EvidenceError {}
