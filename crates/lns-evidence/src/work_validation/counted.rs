// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Named counted replay values shared by validation policies and adapters.

use crate::{
    CountedWorkErrorEvidence, ExecutionDisposition, PhaseKind, PhaseWorkRemainingEvidence,
};

/// Normalized counted accounting-error facts used to compare wire rejection
/// evidence with the report that caused it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountedAccountingError {
    /// The heterogeneous error variant did not belong to the named phase.
    WrongPhase {
        /// Phase selected by the rejection authority.
        phase: PhaseKind,
    },
    /// The report repeated a different allowance.
    AllowanceMismatch {
        /// Phase that rejected the report.
        phase: PhaseKind,
        /// Replay allowance.
        expected: u64,
        /// Reported allowance.
        reported: u64,
    },
    /// Used work exceeded the allowance.
    InvalidUsed {
        /// Phase that rejected the report.
        phase: PhaseKind,
        /// Report allowance.
        allowance: u64,
        /// Reported used work.
        used: u64,
        /// Exact counted cause operands.
        cause: CountedWorkErrorEvidence,
    },
    /// The report falsely claimed exhaustion while work remained.
    FalseAllowanceExhaustion {
        /// Phase that rejected the report.
        phase: PhaseKind,
        /// Replay allowance.
        remaining: u64,
    },
    /// The exhausted phase reported a non-exhaustion outcome.
    ExhaustedAllowanceHasOutcome {
        /// Phase that rejected the report.
        phase: PhaseKind,
        /// Replay allowance.
        remaining: u64,
    },
}

/// Counted remaining allowances used by the generic projected-work policy.
pub type CountedRemaining = PhaseWorkRemainingEvidence<u64, u64, u64, u64, u64, u64, u64>;

/// Reconstructed initial and remaining counted allowances.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountedWorkCursor {
    /// Initial allowances from run setup.
    pub budget: CountedRemaining,
    /// Remaining allowances after the last accepted transaction.
    pub remaining: CountedRemaining,
}

/// The structural outcome needed by counted replay.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CountedPhaseOutcome {
    /// Executed work and its closed disposition.
    Executed {
        /// Counted work consumed by the phase.
        used: u64,
        /// Whether the phase completed, passed, or failed instead of advancing.
        /// Failure operands remain in the original typed report.
        disposition: ExecutionDisposition<()>,
    },
    /// Executed work followed by a typed unavailable stop.
    ExecutedUnavailable {
        /// Counted work consumed before the stop.
        used: u64,
        /// Exact normalized stop cause.
        cause: CountedUnavailableCause,
    },
    /// A phase was unavailable for a direct or blocked reason.
    Unavailable(CountedUnavailableCause),
}

/// The counted projection of a phase-unavailable cause.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountedUnavailableCause {
    /// The phase allowance was zero.
    AllowanceExhausted,
    /// A typed phase precondition prevented execution.
    PreconditionFailed,
    /// A typed protocol rejection prevented execution.
    ProtocolRejected(crate::ProtocolRejection),
    /// The phase was blocked by an earlier phase.
    BlockedBy(PhaseKind),
}
