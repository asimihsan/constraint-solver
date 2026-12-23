// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Readable profiling results without opaque identities.

use serde::{Deserialize, Serialize};

use super::RegisteredWorkload;

/// Readable structural result for one registered workload run.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkloadResult {
    /// Complete descriptor shared by ordinary and DHAT binaries.
    pub workload: RegisteredWorkload,
    /// Number of completed workload runs.
    pub runs: u64,
    /// Every measured run's typed terminal result in seed order.
    pub terminals: Vec<WorkloadTerminal>,
}

/// Readable state retained by a profiling result.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "values")]
pub enum WorkloadState {
    /// N-queens permutation or graph-colouring assignments.
    ByteAssignments(Vec<u8>),
    /// Employee schedule assignments.
    Schedule(Vec<ScheduleShift>),
}

/// JSON-facing employee shift.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScheduleShift {
    /// Day off.
    Off,
    /// Early shift.
    Early,
    /// Late shift.
    Late,
    /// Night shift.
    Night,
}

/// Readable feasibility-first score retained by a profiling result.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkloadScore {
    /// Hard-constraint violations.
    pub violations: u32,
    /// Problem-specific quality.
    pub quality: WorkloadQuality,
}

/// Problem-specific quality beside the universal violation count.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "details")]
pub enum WorkloadQuality {
    /// No soft objective.
    None,
    /// Employee scheduling quality.
    EmployeeSchedule {
        /// Largest staffing overshoot.
        worst_overshoot: u32,
        /// Unhonored preference requests.
        preference_violations: u32,
    },
}

/// Terminal evidence retained in a registered workload result.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "details")]
pub enum WorkloadTerminal {
    /// One LNS run and the lifecycle-owned terminal cause it reached.
    Lns(Box<LnsWorkloadTerminal>),
    /// Candidate selection has no LNS lifecycle cause.
    Candidate {
        /// Feasible repetitions.
        feasible: u64,
        /// Infeasible repetitions.
        infeasible: u64,
    },
}

/// Complete readable result of one LNS run.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LnsWorkloadTerminal {
    /// Input seed.
    pub seed: u64,
    /// Charged iterations.
    pub iterations: u64,
    /// Unspent run budget.
    pub budget_remaining: u64,
    /// Best score.
    pub best_score: WorkloadScore,
    /// Best state.
    pub best_state: WorkloadState,
    /// Final current score.
    pub current_score: WorkloadScore,
    /// Final current state.
    pub current_state: WorkloadState,
    /// Search-stream draws consumed.
    pub rng_draws: u128,
    /// Typed terminal cause.
    pub cause: LnsTerminalCause,
}

/// Readable JSON framing for LNS terminal causes.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "details")]
pub enum LnsTerminalCause {
    /// Whole budget consumed.
    BudgetExhausted,
    /// A named phase allowance could not start more work.
    PhaseWorkExhausted {
        /// Unspent budget.
        budget_remaining: u64,
    },
    /// A phase report exceeded or disagreed with its allowance.
    PhaseWorkAccountingRejected {
        /// Unspent iteration budget.
        budget_remaining: u64,
    },
    /// Driver abandoned the run.
    Abandoned {
        /// Unspent budget.
        budget_remaining: u64,
    },
    /// A state without hard violations satisfied the feasibility stop.
    FeasibilityReached {
        /// Unspent budget.
        budget_remaining: u64,
    },
    /// Target score reached.
    TargetReached {
        /// Unspent budget.
        budget_remaining: u64,
    },
    /// Stagnation bound reached.
    Stagnated {
        /// Unspent budget.
        budget_remaining: u64,
        /// Iterations since best promotion.
        since_best: u64,
    },
    /// Candidate evidence disagreed with the submitted state.
    ContractViolation {
        /// Current state occurrence.
        current_state_ordinal: u64,
        /// Selected action occurrence.
        action_ordinal: u64,
        /// Candidate occurrence.
        candidate_ordinal: u64,
        /// Readable current state key.
        current_key: String,
        /// Readable action evidence.
        action: String,
        /// Readable candidate evidence.
        candidate: String,
        /// Readable submitted state key.
        submitted_state_key: String,
        /// Typed validation failure.
        error: LnsCandidateValidationError,
    },
    /// A consuming proposal transition rejected its structural operands.
    ProposalProtocolViolation {
        /// Typed protocol boundary that rejected the transition.
        cause: LnsProtocolRejection,
    },
}

/// JSON-facing candidate-agreement diagnosis.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", content = "details", rename_all = "kebab-case")]
pub enum LnsCandidateValidationError {
    /// Problem-owned realization validation rejected the submitted state.
    Realization {
        /// Presentation-edge rendering of the problem-owned typed error.
        diagnostic: String,
    },
}

/// JSON-facing proposal protocol rejection.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsProtocolRejection {
    /// A portfolio was composed beneath another portfolio source.
    NestedOperatorPortfolio,
    /// The selected operator capability did not belong to the current portfolio menu.
    InvalidOperatorCapability,
    /// Arbitration and selected-member work could not be composed.
    InvalidSelectionComposition,
    /// Selected action capability belonged to another menu or run state.
    InvalidActionCapability,
    /// Requested-to-realized relation operands were malformed.
    InvalidRequestedRelation,
    /// Changed-to-realized relation operands were malformed.
    InvalidChangedRelation,
    /// Pre-evaluation candidate agreement rejected the submission.
    InvalidCandidateSubmission,
}
