// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Open phase specifications and receipt outcomes.

#![allow(
    missing_docs,
    reason = "phase marker and component accessors are documented by their enclosing ledger contract"
)]

#[path = "ledger.rs"]
mod ledger;
#[path = "live.rs"]
#[doc(hidden)]
pub mod live;
#[path = "replay.rs"]
mod replay;
#[path = "selection.rs"]
mod selection;

pub use super::accounting::{PhaseAllowanceExceeded, checked_phase_allowance};
pub use ledger::{
    PhasePermitSpec, PhaseWorkBudget, PhaseWorkBudgetComponents, PhaseWorkComponents,
    PhaseWorkRemaining, PhaseWorkVector, WorkPhaseReport, WorkVectorStructureError,
};
pub use replay::{CheckedPhaseWorkReplay, PhaseAccountingError, WorkAccountingError};
pub use selection::{
    CountedSelectionArbitration, CountedSelectionCompositionCause,
    CountedSelectionCompositionError, SelectionCompositionError, SelectionCompositionResult,
    SelectionSpec, SelectionWorkSpec,
};

pub(crate) use live::{
    BackendStage, BackendTransition, EvaluationStage, EvaluationTransition,
    LiveAccountingRejectionEvidence, LivePhaseStop, MaterializationStage,
    MaterializationTransition, RealizationStage, RealizationTransition, RepairConstructionStage,
    RepairConstructionTransition, SelectionStage, SelectionStart, SelectionTransition,
    ValidationTransition, start,
};

use std::fmt;

/// The semantic stages of one candidate transaction, in execution order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PhaseKind {
    Selection,
    Realization,
    RepairConstruction,
    Backend,
    Materialization,
    Evaluation,
    Validation,
}

impl PhaseKind {
    /// Every phase in its required execution order.
    pub const ALL: [Self; 7] = [
        Self::Selection,
        Self::Realization,
        Self::RepairConstruction,
        Self::Backend,
        Self::Materialization,
        Self::Evaluation,
        Self::Validation,
    ];
}

impl fmt::Display for PhaseKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Selection => "selection",
            Self::Realization => "realization",
            Self::RepairConstruction => "repair construction",
            Self::Backend => "backend",
            Self::Materialization => "materialization",
            Self::Evaluation => "evaluation",
            Self::Validation => "validation",
        };
        f.write_str(name)
    }
}

mod sealed {
    pub trait Sealed {}
}

/// Compile-time position of one phase in the seven-stage transaction.
pub trait PhaseSlot: sealed::Sealed + 'static {
    /// Readable phase name used by diagnostics and blocked suffixes.
    const KIND: PhaseKind;
}

macro_rules! phase_slot {
    ($name:ident, $kind:ident) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub struct $name;

        impl sealed::Sealed for $name {}

        impl PhaseSlot for $name {
            const KIND: PhaseKind = PhaseKind::$kind;
        }
    };
}

phase_slot!(SelectionSlot, Selection);
phase_slot!(RealizationSlot, Realization);
phase_slot!(RepairConstructionSlot, RepairConstruction);
phase_slot!(BackendSlot, Backend);
phase_slot!(MaterializationSlot, Materialization);
phase_slot!(EvaluationSlot, Evaluation);
phase_slot!(ValidationSlot, Validation);

/// A phase owns its allowance, used value, failure, and accounting error.
///
/// The slot parameter prevents a work specification from installing a backend
/// phase in (for example) the selection position. Operand-rich problem values
/// need only be cloneable, comparable, and debuggable; hashing and scalar
/// surrogates are deliberately not part of this contract.
pub trait PhaseSpec<S: PhaseSlot>: Clone + Eq + fmt::Debug + 'static {
    type Allowance: Clone + Eq + fmt::Debug;
    type Used: Clone + Eq + fmt::Debug;
    type Failure: Clone + Eq + fmt::Debug;
    type AccountingError: Clone + Eq + fmt::Debug;
    type Precondition: Clone + Eq + fmt::Debug;

    /// Checks one phase's componentwise conservation without scalarizing it.
    fn checked_remaining(
        allowance: &Self::Allowance,
        used: &Self::Used,
    ) -> Result<Self::Allowance, Self::AccountingError>;

    /// Whether the current allowance is unable to start this phase.
    fn allowance_exhausted(allowance: &Self::Allowance) -> bool;
}

/// A complete seven-phase work vocabulary chosen by one caller.
pub trait WorkSpec: Clone + Eq + fmt::Debug + 'static {
    type Selection: SelectionSpec;
    type Realization: PhaseSpec<RealizationSlot>;
    type RepairConstruction: PhaseSpec<RepairConstructionSlot>;
    type Backend: PhaseSpec<BackendSlot>;
    type Materialization: PhaseSpec<MaterializationSlot>;
    type Evaluation: PhaseSpec<EvaluationSlot>;
    type Validation: PhaseSpec<ValidationSlot>;
}

/// A simple counter used only by examples and smoke tests.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct CountedWork(pub u64);

/// Error returned when a counted component exceeds its allowance.
pub type CountedWorkError = PhaseAllowanceExceeded<CountedWork, CountedWork>;

macro_rules! counted_phase {
    ($name:ident, $slot:ident) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub struct $name;

        impl PhaseSpec<$slot> for $name {
            type Allowance = CountedWork;
            type Used = CountedWork;
            type Failure = PhaseFailure;
            type AccountingError = CountedWorkError;
            type Precondition = CountedPrecondition;

            fn checked_remaining(
                allowance: &Self::Allowance,
                used: &Self::Used,
            ) -> Result<Self::Allowance, Self::AccountingError> {
                checked_phase_allowance(allowance, used, || {
                    allowance.0.checked_sub(used.0).map(CountedWork)
                })
            }

            fn allowance_exhausted(allowance: &Self::Allowance) -> bool {
                allowance.0 == 0
            }
        }
    };
}

counted_phase!(CountedSelection, SelectionSlot);
counted_phase!(CountedRealization, RealizationSlot);
counted_phase!(CountedRepairConstruction, RepairConstructionSlot);
counted_phase!(CountedBackend, BackendSlot);
counted_phase!(CountedMaterialization, MaterializationSlot);
counted_phase!(CountedEvaluation, EvaluationSlot);
counted_phase!(CountedValidation, ValidationSlot);

/// Convenience seven-phase specification for simple counted examples.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CountedWorkSpec;

impl WorkSpec for CountedWorkSpec {
    type Selection = CountedSelection;
    type Realization = CountedRealization;
    type RepairConstruction = CountedRepairConstruction;
    type Backend = CountedBackend;
    type Materialization = CountedMaterialization;
    type Evaluation = CountedEvaluation;
    type Validation = CountedValidation;
}

/// A typed reason why an executed phase failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PhaseFailureCode {
    ProducerRejected,
    BackendRejected,
    OutputRejected,
}

/// Failure evidence retained by an executed phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("phase {code:?} at operand {operand}")]
pub struct PhaseFailure {
    code: PhaseFailureCode,
    operand: u64,
}

impl PhaseFailure {
    /// Creates a failure with a typed code and producer operand.
    #[must_use]
    pub const fn new(code: PhaseFailureCode, operand: u64) -> Self {
        Self { code, operand }
    }

    #[must_use]
    pub const fn code(self) -> PhaseFailureCode {
        self.code
    }

    #[must_use]
    pub const fn operand(self) -> u64 {
        self.operand
    }
}

/// Typed precondition evidence for the simple counted example vocabulary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CountedPrecondition(pub u64);

/// Why a phase did not start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PhaseUnavailableCause<C> {
    /// The authoritative allowance stored by [`PhaseWork`] cannot start work.
    AllowanceExhausted,
    /// A problem-owned typed precondition prevented the phase from starting.
    PreconditionFailed(C),
    /// The engine rejected protocol structure before this phase could start.
    ProtocolRejected(ProtocolRejection),
    /// An earlier phase was the first blocker.
    BlockedBy(PhaseKind),
}

/// Engine-owned protocol reasons that prevent a phase from starting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProtocolRejection {
    /// A portfolio member attempted to install another portfolio authority.
    NestedOperatorPortfolio,
    /// Portfolio policy returned a capability outside its sealed transaction menu.
    InvalidOperatorCapability,
    /// Portfolio and selected-member work could not be composed exactly.
    InvalidSelectionComposition,
    /// Selected action capability did not belong to the current menu/run/state.
    InvalidActionCapability,
    /// Requested-to-realized relation operands were structurally invalid.
    InvalidRequestedRelation,
    /// Changed-to-realized relation operands were structurally invalid.
    InvalidChangedRelation,
    /// Problem-owned pre-evaluation candidate validation rejected the submission.
    InvalidCandidateSubmission,
}

/// Lifecycle classification of the first phase that stopped a transaction.
///
/// The complete receipt remains the authority for typed failure and
/// precondition operands; this small classification only selects the legal
/// engine transition without flattening those operands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PhaseStopClass {
    /// A phase executed and deliberately stopped as a charged pass.
    ExecutedPass,
    /// A phase started and returned its typed failure evidence.
    ExecutedFailure,
    /// A phase could not start because its typed precondition was absent.
    PreconditionUnavailable,
    /// The phase's authoritative allowance could not start more work.
    AllowanceExhausted,
    /// The engine rejected proposal protocol structure before the phase began.
    ProtocolRejected(ProtocolRejection),
}

/// A phase work disposition after the phase started.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExecutionDisposition<F> {
    Completed,
    /// The phase executed successfully but deliberately produced no candidate.
    Passed,
    Failed(F),
}

/// The result of one phase. Fields are private so reports pass through typed
/// constructors rather than being assembled from unrelated values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PhaseWorkOutcome<Used, Failure, Precondition> {
    Executed {
        used: Used,
        disposition: ExecutionDisposition<Failure>,
    },
    /// Work executed before a typed precondition or protocol stop.
    ExecutedUnavailable {
        /// Exact work completed before the stop.
        used: Used,
        /// Typed reason no successor could start.
        cause: PhaseUnavailableCause<Precondition>,
    },
    Unavailable(PhaseUnavailableCause<Precondition>),
}

/// One phase's observed allowance and outcome.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhaseWork<P, S>
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    allowance: P::Allowance,
    outcome: PhaseWorkOutcome<P::Used, P::Failure, P::Precondition>,
    slot: std::marker::PhantomData<S>,
}

impl<P, S> PhaseWork<P, S>
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    /// Decodes a completed phase report. Live execution uses the private
    /// permit-consuming constructor instead.
    #[must_use]
    pub fn decode_completed(allowance: P::Allowance, used: P::Used) -> Self {
        Self {
            allowance,
            outcome: PhaseWorkOutcome::Executed {
                used,
                disposition: ExecutionDisposition::Completed,
            },
            slot: std::marker::PhantomData,
        }
    }

    /// Decodes an executed charged pass while retaining spent work.
    #[must_use]
    pub fn decode_passed(allowance: P::Allowance, used: P::Used) -> Self {
        Self {
            allowance,
            outcome: PhaseWorkOutcome::Executed {
                used,
                disposition: ExecutionDisposition::Passed,
            },
            slot: std::marker::PhantomData,
        }
    }

    /// Decodes an executed failure while retaining spent work.
    #[must_use]
    pub fn decode_failed(allowance: P::Allowance, used: P::Used, failure: P::Failure) -> Self {
        Self {
            allowance,
            outcome: PhaseWorkOutcome::Executed {
                used,
                disposition: ExecutionDisposition::Failed(failure),
            },
            slot: std::marker::PhantomData,
        }
    }

    /// Decodes a phase that never started.
    #[must_use]
    pub fn decode_unavailable(
        allowance: P::Allowance,
        cause: PhaseUnavailableCause<P::Precondition>,
    ) -> Self {
        Self {
            allowance,
            outcome: PhaseWorkOutcome::Unavailable(cause),
            slot: std::marker::PhantomData,
        }
    }

    /// Decodes executed work followed by a typed unavailable stop.
    #[must_use]
    pub fn decode_executed_unavailable(
        allowance: P::Allowance,
        used: P::Used,
        cause: PhaseUnavailableCause<P::Precondition>,
    ) -> Self {
        Self {
            allowance,
            outcome: PhaseWorkOutcome::ExecutedUnavailable { used, cause },
            slot: std::marker::PhantomData,
        }
    }

    #[must_use]
    pub const fn allowance(&self) -> &P::Allowance {
        &self.allowance
    }

    #[must_use]
    pub const fn outcome(&self) -> &PhaseWorkOutcome<P::Used, P::Failure, P::Precondition> {
        &self.outcome
    }
}
