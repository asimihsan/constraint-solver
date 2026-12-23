// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Named phase-work vectors and the live stage capability.

use std::fmt;
use std::marker::PhantomData;

use super::super::WorkPermitBinding;

#[path = "validation.rs"]
mod validation;

use super::{
    BackendSlot, EvaluationSlot, MaterializationSlot, PhaseKind, PhaseSlot, PhaseSpec, PhaseWork,
    RealizationSlot, RepairConstructionSlot, SelectionSlot, ValidationSlot, WorkSpec,
};

type SelectionAllowance<W> = <<W as WorkSpec>::Selection as PhaseSpec<SelectionSlot>>::Allowance;
type RealizationAllowance<W> =
    <<W as WorkSpec>::Realization as PhaseSpec<RealizationSlot>>::Allowance;
type RepairAllowance<W> =
    <<W as WorkSpec>::RepairConstruction as PhaseSpec<RepairConstructionSlot>>::Allowance;
type BackendAllowance<W> = <<W as WorkSpec>::Backend as PhaseSpec<BackendSlot>>::Allowance;
type MaterializationAllowance<W> =
    <<W as WorkSpec>::Materialization as PhaseSpec<MaterializationSlot>>::Allowance;
type EvaluationAllowance<W> = <<W as WorkSpec>::Evaluation as PhaseSpec<EvaluationSlot>>::Allowance;
type ValidationAllowance<W> = <<W as WorkSpec>::Validation as PhaseSpec<ValidationSlot>>::Allowance;

pub(super) type SelectionWork<W> = PhaseWork<<W as WorkSpec>::Selection, SelectionSlot>;
pub(super) type RealizationWork<W> = PhaseWork<<W as WorkSpec>::Realization, RealizationSlot>;
pub(super) type RepairWork<W> =
    PhaseWork<<W as WorkSpec>::RepairConstruction, RepairConstructionSlot>;
pub(super) type BackendWork<W> = PhaseWork<<W as WorkSpec>::Backend, BackendSlot>;
pub(super) type MaterializationWork<W> =
    PhaseWork<<W as WorkSpec>::Materialization, MaterializationSlot>;
pub(super) type EvaluationWork<W> = PhaseWork<<W as WorkSpec>::Evaluation, EvaluationSlot>;
pub(super) type ValidationWork<W> = PhaseWork<<W as WorkSpec>::Validation, ValidationSlot>;

/// Maps a sealed phase slot to the one specification and allowance it owns.
///
/// This mapping is the only place that projects a full remaining vector into a
/// live stage capability.  Callers cannot construct a permit for a different
/// slot because the slot implementations are sealed.
pub trait PhasePermitSpec<W: WorkSpec>: PhaseSlot + Sized {
    /// The phase specification owned by this slot.
    type Spec: PhaseSpec<Self>;

    /// Borrows only this slot's current allowance.
    fn allowance(remaining: &PhaseWorkRemaining<W>) -> &<Self::Spec as PhaseSpec<Self>>::Allowance;

    /// Replaces only this slot's current allowance after checked charging.
    fn set_allowance(
        remaining: &mut PhaseWorkRemaining<W>,
        allowance: <Self::Spec as PhaseSpec<Self>>::Allowance,
    );
}

macro_rules! phase_permit_spec {
    ($slot:ty, $field:ident, $setter:ident, $spec:ident) => {
        impl<W: WorkSpec> PhasePermitSpec<W> for $slot {
            type Spec = W::$spec;

            fn allowance(
                remaining: &PhaseWorkRemaining<W>,
            ) -> &<Self::Spec as PhaseSpec<Self>>::Allowance {
                remaining.$field()
            }

            fn set_allowance(
                remaining: &mut PhaseWorkRemaining<W>,
                allowance: <Self::Spec as PhaseSpec<Self>>::Allowance,
            ) {
                remaining.$setter(allowance);
            }
        }
    };
}

phase_permit_spec!(SelectionSlot, selection, set_selection, Selection);
phase_permit_spec!(RealizationSlot, realization, set_realization, Realization);
phase_permit_spec!(
    RepairConstructionSlot,
    repair_construction,
    set_repair_construction,
    RepairConstruction
);
phase_permit_spec!(BackendSlot, backend, set_backend, Backend);
phase_permit_spec!(
    MaterializationSlot,
    materialization,
    set_materialization,
    Materialization
);
phase_permit_spec!(EvaluationSlot, evaluation, set_evaluation, Evaluation);
phase_permit_spec!(ValidationSlot, validation, set_validation, Validation);

/// Named initial allowances. Every field names its semantic stage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhaseWorkBudgetComponents<W: WorkSpec> {
    pub selection: SelectionAllowance<W>,
    pub realization: RealizationAllowance<W>,
    pub repair_construction: RepairAllowance<W>,
    pub backend: BackendAllowance<W>,
    pub materialization: MaterializationAllowance<W>,
    pub evaluation: EvaluationAllowance<W>,
    pub validation: ValidationAllowance<W>,
}

/// The seven initial phase allowances.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhaseWorkBudget<W: WorkSpec> {
    components: PhaseWorkBudgetComponents<W>,
}

impl<W: WorkSpec> PhaseWorkBudget<W> {
    /// Creates a budget from named semantic components.
    #[must_use]
    pub const fn from_components(components: PhaseWorkBudgetComponents<W>) -> Self {
        Self { components }
    }

    /// Returns the initial remaining-work vector.
    #[must_use]
    pub fn remaining(&self) -> PhaseWorkRemaining<W> {
        PhaseWorkRemaining {
            selection: self.components.selection.clone(),
            realization: self.components.realization.clone(),
            repair_construction: self.components.repair_construction.clone(),
            backend: self.components.backend.clone(),
            materialization: self.components.materialization.clone(),
            evaluation: self.components.evaluation.clone(),
            validation: self.components.validation.clone(),
        }
    }
}

/// Remaining allowances after accepted phase reports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhaseWorkRemaining<W: WorkSpec> {
    selection: SelectionAllowance<W>,
    realization: RealizationAllowance<W>,
    repair_construction: RepairAllowance<W>,
    backend: BackendAllowance<W>,
    materialization: MaterializationAllowance<W>,
    evaluation: EvaluationAllowance<W>,
    validation: ValidationAllowance<W>,
}

impl<W: WorkSpec> PhaseWorkRemaining<W> {
    #[must_use]
    pub const fn selection(&self) -> &SelectionAllowance<W> {
        &self.selection
    }
    #[must_use]
    pub const fn realization(&self) -> &RealizationAllowance<W> {
        &self.realization
    }
    #[must_use]
    pub const fn repair_construction(&self) -> &RepairAllowance<W> {
        &self.repair_construction
    }
    #[must_use]
    pub const fn backend(&self) -> &BackendAllowance<W> {
        &self.backend
    }
    #[must_use]
    pub const fn materialization(&self) -> &MaterializationAllowance<W> {
        &self.materialization
    }
    #[must_use]
    pub const fn evaluation(&self) -> &EvaluationAllowance<W> {
        &self.evaluation
    }
    #[must_use]
    pub const fn validation(&self) -> &ValidationAllowance<W> {
        &self.validation
    }

    pub(super) fn set_selection(&mut self, allowance: SelectionAllowance<W>) {
        self.selection = allowance;
    }

    pub(super) fn set_realization(&mut self, allowance: RealizationAllowance<W>) {
        self.realization = allowance;
    }

    pub(super) fn set_repair_construction(&mut self, allowance: RepairAllowance<W>) {
        self.repair_construction = allowance;
    }

    pub(super) fn set_backend(&mut self, allowance: BackendAllowance<W>) {
        self.backend = allowance;
    }

    pub(super) fn set_materialization(&mut self, allowance: MaterializationAllowance<W>) {
        self.materialization = allowance;
    }

    pub(super) fn set_evaluation(&mut self, allowance: EvaluationAllowance<W>) {
        self.evaluation = allowance;
    }

    pub(super) fn set_validation(&mut self, allowance: ValidationAllowance<W>) {
        self.validation = allowance;
    }
}

/// A run-bound, stage-specific, single-use work capability.
///
/// The engine mints permits from the live stage chain and keeps them private.
/// Proposal code consumes its staged value with typed used-work reports;
/// permits are neither cloneable nor interchangeable between phase slots.
///
/// Proposal-stage compile-fail laws belong on the public consuming proposal
/// facade, where callers own staged values and submit typed used work. That
/// facade has not landed yet; keeping compile-fail examples here would only
/// prove that this private engine type cannot be imported.
pub(super) struct PhaseWorkPermit<'run, W: WorkSpec, S: PhasePermitSpec<W>> {
    remaining: PhaseWorkRemaining<W>,
    binding: &'run WorkPermitBinding,
    slot: PhantomData<S>,
}

impl<'run, W: WorkSpec, S: PhasePermitSpec<W>> PhaseWorkPermit<'run, W, S> {
    pub(super) fn mint(remaining: PhaseWorkRemaining<W>, binding: &'run WorkPermitBinding) -> Self {
        Self {
            remaining,
            binding,
            slot: PhantomData,
        }
    }

    pub(super) fn into_parts(self) -> (PhaseWorkRemaining<W>, &'run WorkPermitBinding) {
        (self.remaining, self.binding)
    }

    /// Borrows only the allowance for the current stage.
    #[must_use]
    pub(super) fn allowance(&self) -> &<S::Spec as PhaseSpec<S>>::Allowance {
        S::allowance(&self.remaining)
    }

    pub(super) fn remaining(&self) -> &PhaseWorkRemaining<W> {
        &self.remaining
    }
}

/// Named decoded components of one complete transaction receipt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhaseWorkComponents<W: WorkSpec> {
    pub selection: SelectionWork<W>,
    pub realization: RealizationWork<W>,
    pub repair_construction: RepairWork<W>,
    pub backend: BackendWork<W>,
    pub materialization: MaterializationWork<W>,
    pub evaluation: EvaluationWork<W>,
    pub validation: ValidationWork<W>,
}

/// A structurally validated heterogeneous receipt for one transaction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhaseWorkVector<W: WorkSpec> {
    components: PhaseWorkComponents<W>,
}

/// One phase's full typed receipt, retained when a later phase makes a vector
/// structurally invalid.
///
/// The variant preserves that phase's allowance, used work, failure, and
/// precondition operands without scalarization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkPhaseReport<W: WorkSpec> {
    /// The selection phase's full report.
    Selection(SelectionWork<W>),
    /// The realization phase's full report.
    Realization(RealizationWork<W>),
    /// The repair-construction phase's full report.
    RepairConstruction(RepairWork<W>),
    /// The backend phase's full report.
    Backend(BackendWork<W>),
    /// The materialization phase's full report.
    Materialization(MaterializationWork<W>),
    /// The evaluation phase's full report.
    Evaluation(EvaluationWork<W>),
    /// The validation phase's full report.
    Validation(ValidationWork<W>),
}

impl<W: WorkSpec> WorkPhaseReport<W> {
    /// Returns the semantic phase named by this report.
    #[must_use]
    pub const fn phase(&self) -> PhaseKind {
        match self {
            Self::Selection(_) => PhaseKind::Selection,
            Self::Realization(_) => PhaseKind::Realization,
            Self::RepairConstruction(_) => PhaseKind::RepairConstruction,
            Self::Backend(_) => PhaseKind::Backend,
            Self::Materialization(_) => PhaseKind::Materialization,
            Self::Evaluation(_) => PhaseKind::Evaluation,
            Self::Validation(_) => PhaseKind::Validation,
        }
    }
}

/// A malformed suffix with exact expected and reported operands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkVectorStructureError<W: WorkSpec> {
    /// The first unavailable phase incorrectly claimed to be blocked.
    FirstUnavailableIsBlocked {
        /// The phase whose direct cause was reported.
        phase: PhaseKind,
        /// The complete typed report, including its exact cause operands.
        reported: WorkPhaseReport<W>,
    },
    /// A blocked suffix named a different first blocker than the authoritative one.
    WrongBlockedSuffix {
        /// The phase whose blocker was malformed.
        phase: PhaseKind,
        /// The first phase that actually blocked the transaction.
        expected_blocker: PhaseKind,
        /// The complete typed report, including its reported blocker and operands.
        reported: WorkPhaseReport<W>,
    },
    /// A later phase invented a direct cause after an earlier blocker.
    DirectCauseAfterBlocker {
        /// The phase whose direct cause was malformed.
        phase: PhaseKind,
        /// The first phase that blocked the transaction.
        expected_blocker: PhaseKind,
        /// The complete typed report, including the direct cause operands.
        reported: WorkPhaseReport<W>,
    },
    /// A later phase executed after an earlier blocker.
    ExecutedAfterBlocker {
        /// The phase that incorrectly executed.
        phase: PhaseKind,
        /// The first phase that blocked the transaction.
        expected_blocker: PhaseKind,
        /// The complete typed report, including used and failure operands.
        reported: WorkPhaseReport<W>,
    },
}

#[expect(
    clippy::use_debug,
    reason = "heterogeneous diagnostics retain exact typed reports"
)]
impl<W: WorkSpec> fmt::Display for WorkVectorStructureError<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FirstUnavailableIsBlocked { phase, reported } => write!(
                f,
                "{phase} is the first unavailable phase but reports {reported:?}"
            ),
            Self::WrongBlockedSuffix {
                phase,
                expected_blocker,
                reported,
            } => write!(
                f,
                "{phase} reports {reported:?}; expected blocker {expected_blocker}"
            ),
            Self::DirectCauseAfterBlocker {
                phase,
                expected_blocker,
                reported,
            } => write!(
                f,
                "{phase} reports direct cause {reported:?} after first blocker {expected_blocker}"
            ),
            Self::ExecutedAfterBlocker {
                phase,
                expected_blocker,
                reported,
            } => write!(
                f,
                "{phase} executed with {reported:?} after first blocker {expected_blocker}"
            ),
        }
    }
}

impl<W: WorkSpec> std::error::Error for WorkVectorStructureError<W> {}

impl<W: WorkSpec> PhaseWorkVector<W> {
    pub(super) fn from_live_components(components: PhaseWorkComponents<W>) -> Self {
        Self { components }
    }

    /// Validates named decoded components. Live construction additionally
    /// consumes the stage-specific permit chain.
    pub fn try_from_components(
        components: PhaseWorkComponents<W>,
    ) -> Result<Self, WorkVectorStructureError<W>> {
        validation::validate_suffixes::<W>(&components)?;
        Ok(Self { components })
    }

    #[must_use]
    pub const fn selection(&self) -> &SelectionWork<W> {
        &self.components.selection
    }
    #[must_use]
    pub const fn realization(&self) -> &RealizationWork<W> {
        &self.components.realization
    }
    #[must_use]
    pub const fn repair_construction(&self) -> &RepairWork<W> {
        &self.components.repair_construction
    }
    #[must_use]
    pub const fn backend(&self) -> &BackendWork<W> {
        &self.components.backend
    }
    #[must_use]
    pub const fn materialization(&self) -> &MaterializationWork<W> {
        &self.components.materialization
    }
    #[must_use]
    pub const fn evaluation(&self) -> &EvaluationWork<W> {
        &self.components.evaluation
    }
    #[must_use]
    pub const fn validation(&self) -> &ValidationWork<W> {
        &self.components.validation
    }

    /// Returns the first direct stop in deterministic phase order.
    ///
    /// Exact failure and precondition operands remain available in the named
    /// report returned by the phase accessors.
    #[must_use]
    pub fn first_stop(&self) -> Option<(PhaseKind, super::PhaseStopClass)> {
        macro_rules! classify {
            ($phase:ident, $report:expr) => {
                if let Some(class) = classify_outcome($report.outcome()) {
                    return Some((PhaseKind::$phase, class));
                }
            };
        }
        classify!(Selection, self.selection());
        classify!(Realization, self.realization());
        classify!(RepairConstruction, self.repair_construction());
        classify!(Backend, self.backend());
        classify!(Materialization, self.materialization());
        classify!(Evaluation, self.evaluation());
        classify!(Validation, self.validation());
        None
    }
}

fn classify_outcome<Used, Failure, Precondition>(
    outcome: &super::PhaseWorkOutcome<Used, Failure, Precondition>,
) -> Option<super::PhaseStopClass> {
    match outcome {
        super::PhaseWorkOutcome::Executed {
            disposition: super::ExecutionDisposition::Passed,
            ..
        } => Some(super::PhaseStopClass::ExecutedPass),
        super::PhaseWorkOutcome::Executed {
            disposition: super::ExecutionDisposition::Failed(_),
            ..
        } => Some(super::PhaseStopClass::ExecutedFailure),
        super::PhaseWorkOutcome::ExecutedUnavailable {
            cause: super::PhaseUnavailableCause::ProtocolRejected(cause),
            ..
        }
        | super::PhaseWorkOutcome::Unavailable(super::PhaseUnavailableCause::ProtocolRejected(
            cause,
        )) => Some(super::PhaseStopClass::ProtocolRejected(*cause)),
        super::PhaseWorkOutcome::ExecutedUnavailable { .. } => {
            Some(super::PhaseStopClass::PreconditionUnavailable)
        }
        super::PhaseWorkOutcome::Executed {
            disposition: super::ExecutionDisposition::Completed,
            ..
        }
        | super::PhaseWorkOutcome::Unavailable(super::PhaseUnavailableCause::BlockedBy(_)) => None,
        super::PhaseWorkOutcome::Unavailable(super::PhaseUnavailableCause::PreconditionFailed(
            _,
        )) => Some(super::PhaseStopClass::PreconditionUnavailable),
        super::PhaseWorkOutcome::Unavailable(super::PhaseUnavailableCause::AllowanceExhausted) => {
            Some(super::PhaseStopClass::AllowanceExhausted)
        }
    }
}
