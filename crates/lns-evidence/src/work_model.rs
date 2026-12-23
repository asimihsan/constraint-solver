// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Readable wire projections of heterogeneous phase-work evidence.

#![expect(
    missing_docs,
    reason = "named wire variants and fields are documented by their enclosing phase contracts"
)]

use serde::{Deserialize, Serialize};

use crate::ProtocolRejection;

/// Semantic phase named by blocked-suffix evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhaseKind {
    Selection,
    Realization,
    RepairConstruction,
    Backend,
    Materialization,
    Evaluation,
    Validation,
}

/// Exact reason a phase did not start.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum PhaseUnavailableCause<C> {
    AllowanceExhausted,
    PreconditionFailed(C),
    ProtocolRejected(ProtocolRejection),
    BlockedBy(PhaseKind),
}

/// Executed phase disposition retaining an exact failure value.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum ExecutionDisposition<F> {
    Completed,
    Passed,
    Failed(F),
}

/// Exact executed or unavailable outcome for one phase.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum PhaseWorkOutcome<U, F, C> {
    Executed {
        used: U,
        disposition: ExecutionDisposition<F>,
    },
    ExecutedUnavailable {
        used: U,
        cause: PhaseUnavailableCause<C>,
    },
    Unavailable(PhaseUnavailableCause<C>),
}

/// One phase's allowance and exact outcome.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseWorkEvidence<A, U, F, C> {
    pub allowance: A,
    pub outcome: PhaseWorkOutcome<U, F, C>,
}

/// Named seven-phase receipt. Each field retains its domain-owned type.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseWorkVectorEvidence<S, R, C, B, M, E, V> {
    pub selection: S,
    pub realization: R,
    pub repair_construction: C,
    pub backend: B,
    pub materialization: M,
    pub evaluation: E,
    pub validation: V,
}

/// Named remaining allowance vector.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhaseWorkRemainingEvidence<S, R, C, B, M, E, V> {
    pub selection: S,
    pub realization: R,
    pub repair_construction: C,
    pub backend: B,
    pub materialization: M,
    pub evaluation: E,
    pub validation: V,
}

/// Work evidence attached to one transaction.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransactionWorkEvidence<Receipt, Terminal, Remaining> {
    pub receipt: Option<Receipt>,
    pub terminal: Option<Terminal>,
    pub remaining: Remaining,
}

/// Setup work and the initial named phase allowances.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunWorkEvidence<Setup, Remaining> {
    pub setup_evaluation: Setup,
    pub phase_budget: Remaining,
}

/// Phase evidence at exactly one lifecycle boundary.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", deny_unknown_fields)]
pub enum LifecyclePhaseEvidence<Start, Transaction, Terminal> {
    /// Run setup evaluation and initial allowances.
    Start(Start),
    /// One transaction's receipt, terminal facts, and remaining allowances.
    Transaction(Transaction),
    /// Initial and final allowance vectors at run termination.
    Terminal(Terminal),
}

/// Initial and final phase allowances retained at run termination.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerminalWorkEvidence<Remaining> {
    /// Initial named allowance vector.
    pub phase_budget: Remaining,
    /// Exact named allowance vector after the final transaction.
    pub phase_remaining: Remaining,
}
