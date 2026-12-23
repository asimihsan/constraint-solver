// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Experiment-local projections of engine-owned boundary and failure evidence.

use constraint_solver_lns::RngEvidence;
use serde::{Deserialize, Serialize};

use super::ReadableState;

/// Engine-observed start and RNG replay boundaries for one isolated trial.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TrialBoundaryEvidence {
    /// Initial key emitted by the engine.
    pub engine_initial: ReadableState,
    /// RNG replay point before the first proposal.
    pub start_rng: RngEvidence,
    /// RNG replay point at terminal.
    pub terminal_rng: RngEvidence,
    /// Whether the recorder contained exactly start, transactions, then terminal.
    pub lifecycle_order_valid: bool,
}

/// Typed unavailable-action cause.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UnavailableCauseEvidence {
    /// Action was inapplicable to this state.
    Inapplicable,
    /// Required backend was unavailable.
    BackendUnavailable,
}

/// One unavailable action retained by occurrence rather than rendered text.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UnavailableActionIssue {
    /// Transaction occurrence.
    pub transaction: u64,
    /// Position in the sealed legal menu.
    pub action_ordinal: u64,
    /// Typed unavailability cause.
    pub cause: UnavailableCauseEvidence,
}

/// Whether a charged pass stopped before or after materialization.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PassStageEvidence {
    /// No candidate state was materialized.
    PreMaterialization,
    /// A candidate state was materialized.
    Materialized,
}

/// Typed charged-pass cause.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PassCauseEvidence {
    /// A phase deliberately stopped after retaining exact executed work.
    PhasePassed,
    /// A phase executed and failed.
    PhaseFailed,
    /// A phase precondition was unavailable.
    PhaseUnavailable,
}

/// One charged pass retained with its exact occurrences.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PassIssue {
    /// Transaction occurrence.
    pub transaction: u64,
    /// Charged iteration occurrence.
    pub iteration: u64,
    /// Materialization stage.
    pub stage: PassStageEvidence,
    /// Typed pass cause.
    pub cause: PassCauseEvidence,
}

/// Typed proposer protocol rejection.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProtocolRejectionEvidence {
    /// A portfolio was composed beneath another portfolio source.
    NestedOperatorPortfolio,
    /// The selected operator capability was not valid for this menu.
    InvalidOperatorCapability,
    /// Arbitration and selected-member work could not be composed.
    InvalidSelectionComposition,
    /// Action capability did not belong to the current menu/run/state.
    InvalidActionCapability,
    /// Requested-to-realized operands were invalid.
    InvalidRequestedRelation,
    /// Changed-to-realized operands were invalid.
    InvalidChangedRelation,
    /// Candidate submission failed structural validation.
    InvalidCandidateSubmission,
}

/// Typed uncharged exhaustion cause.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "kebab-case")]
pub enum ExhaustionCauseEvidence {
    /// Phase allowance was exhausted.
    PhaseWorkExhausted,
    /// Phase work accounting was rejected.
    PhaseWorkAccountingRejected,
    /// Proposal structure was rejected.
    ProtocolRejected(ProtocolRejectionEvidence),
    /// Submitted candidate disagreed with its facts.
    InvalidCandidateSubmission,
}

/// One uncharged exhausted transaction.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ExhaustionIssue {
    /// Transaction occurrence.
    pub transaction: u64,
    /// Typed exhaustion cause.
    pub cause: ExhaustionCauseEvidence,
}

/// Lossless proposal terminal shape retained without generic debug strings.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProposalStopEvidence {
    /// A complete phase receipt stopped proposal execution.
    Stopped,
    /// Phase accounting rejected a report.
    AccountingRejected,
    /// Arbitration and member selection work could not be composed.
    SelectionCompositionRejected,
    /// Operator capability validation rejected the selection.
    OperatorSelectionRejected,
    /// Charging rejected arbitration work retained with an invalid selection.
    OperatorSelectionAccountingRejected,
}

/// Typed run-terminal failure detail.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum TerminalFailureEvidence {
    /// Phase work was exhausted with iterations still available.
    PhaseWorkExhausted {
        /// Whole-run iteration budget remaining.
        budget_remaining: u64,
    },
    /// Phase work accounting was rejected.
    PhaseWorkAccountingRejected {
        /// Whole-run iteration budget remaining.
        budget_remaining: u64,
    },
    /// Candidate submission violated its structural contract.
    InvalidCandidateSubmission,
    /// Proposal protocol was rejected.
    ProposalProtocolRejected,
    /// Driver abandoned the run.
    Abandoned {
        /// Whole-run iteration budget remaining.
        budget_remaining: u64,
    },
    /// No new best appeared within the configured bound.
    Stagnated {
        /// Whole-run iteration budget remaining.
        budget_remaining: u64,
        /// Iterations elapsed since the best state changed.
        since_best: u64,
    },
}

/// Complete typed issue census for a trial.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct TrialIssueEvidence {
    /// Every unavailable action.
    pub unavailable_actions: Vec<UnavailableActionIssue>,
    /// Every charged pass.
    pub passes: Vec<PassIssue>,
    /// Every uncharged exhaustion.
    pub exhaustions: Vec<ExhaustionIssue>,
    /// Every proposal terminal shape paired with its transaction occurrence.
    pub proposal_stops: Vec<(u64, ProposalStopEvidence)>,
    /// Run-terminal failure detail, absent for target/budget endpoints.
    pub terminal_failure: Option<TerminalFailureEvidence>,
}
