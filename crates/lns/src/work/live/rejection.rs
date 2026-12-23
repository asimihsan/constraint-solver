// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Lossless authorities for live phase-accounting rejection.
//!
//! A rejected report is not a substitute for the transaction prefix that
//! produced it. Each variant therefore names the phase that rejected the
//! report and retains every earlier report, the invalid current report, the
//! exact typed accounting error, and the unconsumed permit carrying the last
//! valid remaining vector.

use super::super::PhaseWork;
use super::super::ledger::{
    BackendWork, EvaluationWork, MaterializationWork, PhasePermitSpec, PhaseWorkPermit,
    PhaseWorkRemaining, RealizationWork, RepairWork, SelectionWork, ValidationWork,
};
use super::super::replay::ErrorFor;
use super::super::{
    BackendSlot, EvaluationSlot, MaterializationSlot, RealizationSlot, RepairConstructionSlot,
    SelectionSlot, ValidationSlot, WorkSpec,
};

/// The raw current-phase failure before its stage-specific prior prefix is
/// attached. It is private to the live module and cannot be cloned or reused.
pub(super) struct RawAccountingRejection<'run, W, S>
where
    W: WorkSpec,
    S: PhasePermitSpec<W>,
{
    pub permit: PhaseWorkPermit<'run, W, S>,
    pub invalid: PhaseWork<S::Spec, S>,
    pub error: ErrorFor<S::Spec, S>,
}

/// Opaque ownership of the rejected phase capability.
///
/// This crosses the crate-private rejection boundary without making the raw
/// permit nameable outside the phase-work implementation.
pub(crate) struct RejectedPermit<'run, W: WorkSpec, S: PhasePermitSpec<W>>(
    PhaseWorkPermit<'run, W, S>,
);

impl<'run, W: WorkSpec, S: PhasePermitSpec<W>> RejectedPermit<'run, W, S> {
    pub(super) const fn new(permit: PhaseWorkPermit<'run, W, S>) -> Self {
        Self(permit)
    }

    fn into_parts(
        self,
    ) -> (
        PhaseWorkRemaining<W>,
        &'run super::super::super::WorkPermitBinding,
    ) {
        self.0.into_parts()
    }
}

/// Lossless, non-cloneable evidence of a live accounting rejection.
pub(crate) enum LiveAccountingRejection<'run, W: WorkSpec, Prefix> {
    /// Selection rejected before any prior phase report existed.
    Selection {
        prefix: Prefix,
        permit: RejectedPermit<'run, W, SelectionSlot>,
        invalid: SelectionWork<W>,
        error: ErrorFor<W::Selection, SelectionSlot>,
    },
    /// Realization rejected after selection was accounted.
    Realization {
        prefix: Prefix,
        selection: SelectionWork<W>,
        permit: RejectedPermit<'run, W, RealizationSlot>,
        invalid: RealizationWork<W>,
        error: ErrorFor<W::Realization, RealizationSlot>,
    },
    /// Repair construction rejected after selection and realization.
    RepairConstruction {
        prefix: Prefix,
        selection: SelectionWork<W>,
        realization: RealizationWork<W>,
        permit: RejectedPermit<'run, W, RepairConstructionSlot>,
        invalid: RepairWork<W>,
        error: ErrorFor<W::RepairConstruction, RepairConstructionSlot>,
    },
    /// Backend rejected after the first three phases.
    Backend {
        prefix: Prefix,
        selection: SelectionWork<W>,
        realization: RealizationWork<W>,
        repair_construction: RepairWork<W>,
        permit: RejectedPermit<'run, W, BackendSlot>,
        invalid: BackendWork<W>,
        error: ErrorFor<W::Backend, BackendSlot>,
    },
    /// Materialization rejected after the first four phases.
    Materialization {
        prefix: Prefix,
        selection: SelectionWork<W>,
        realization: RealizationWork<W>,
        repair_construction: RepairWork<W>,
        backend: BackendWork<W>,
        permit: RejectedPermit<'run, W, MaterializationSlot>,
        invalid: MaterializationWork<W>,
        error: ErrorFor<W::Materialization, MaterializationSlot>,
    },
    /// Evaluation rejected after the first five phases.
    Evaluation {
        prefix: Prefix,
        selection: SelectionWork<W>,
        realization: RealizationWork<W>,
        repair_construction: RepairWork<W>,
        backend: BackendWork<W>,
        materialization: MaterializationWork<W>,
        permit: RejectedPermit<'run, W, EvaluationSlot>,
        invalid: EvaluationWork<W>,
        error: ErrorFor<W::Evaluation, EvaluationSlot>,
    },
    /// Validation rejected after all earlier phases.
    Validation {
        prefix: Prefix,
        selection: SelectionWork<W>,
        realization: RealizationWork<W>,
        repair_construction: RepairWork<W>,
        backend: BackendWork<W>,
        materialization: MaterializationWork<W>,
        evaluation: EvaluationWork<W>,
        permit: RejectedPermit<'run, W, ValidationSlot>,
        invalid: ValidationWork<W>,
        error: ErrorFor<W::Validation, ValidationSlot>,
    },
}

/// Permit-free immutable evidence of one live accounting rejection.
pub(crate) enum LiveAccountingRejectionEvidence<W: WorkSpec, Prefix> {
    Selection(SelectionAccountingRejection<W, Prefix>),
    Realization(RealizationAccountingRejection<W, Prefix>),
    RepairConstruction(RepairConstructionAccountingRejection<W, Prefix>),
    Backend(BackendAccountingRejection<W, Prefix>),
    Materialization(MaterializationAccountingRejection<W, Prefix>),
    Evaluation(EvaluationAccountingRejection<W, Prefix>),
    Validation(ValidationAccountingRejection<W, Prefix>),
}

pub(crate) struct SelectionAccountingRejection<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub invalid: SelectionWork<W>,
    pub error: ErrorFor<W::Selection, SelectionSlot>,
    pub remaining: PhaseWorkRemaining<W>,
}

pub(crate) struct RealizationAccountingRejection<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub selection: SelectionWork<W>,
    pub invalid: RealizationWork<W>,
    pub error: ErrorFor<W::Realization, RealizationSlot>,
    pub remaining: PhaseWorkRemaining<W>,
}

pub(crate) struct RepairConstructionAccountingRejection<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub selection: SelectionWork<W>,
    pub realization: RealizationWork<W>,
    pub invalid: RepairWork<W>,
    pub error: ErrorFor<W::RepairConstruction, RepairConstructionSlot>,
    pub remaining: PhaseWorkRemaining<W>,
}

pub(crate) struct BackendAccountingRejection<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub selection: SelectionWork<W>,
    pub realization: RealizationWork<W>,
    pub repair_construction: RepairWork<W>,
    pub invalid: BackendWork<W>,
    pub error: ErrorFor<W::Backend, BackendSlot>,
    pub remaining: PhaseWorkRemaining<W>,
}

pub(crate) struct MaterializationAccountingRejection<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub selection: SelectionWork<W>,
    pub realization: RealizationWork<W>,
    pub repair_construction: RepairWork<W>,
    pub backend: BackendWork<W>,
    pub invalid: MaterializationWork<W>,
    pub error: ErrorFor<W::Materialization, MaterializationSlot>,
    pub remaining: PhaseWorkRemaining<W>,
}

pub(crate) struct EvaluationAccountingRejection<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub selection: SelectionWork<W>,
    pub realization: RealizationWork<W>,
    pub repair_construction: RepairWork<W>,
    pub backend: BackendWork<W>,
    pub materialization: MaterializationWork<W>,
    pub invalid: EvaluationWork<W>,
    pub error: ErrorFor<W::Evaluation, EvaluationSlot>,
    pub remaining: PhaseWorkRemaining<W>,
}

pub(crate) struct ValidationAccountingRejection<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub selection: SelectionWork<W>,
    pub realization: RealizationWork<W>,
    pub repair_construction: RepairWork<W>,
    pub backend: BackendWork<W>,
    pub materialization: MaterializationWork<W>,
    pub evaluation: EvaluationWork<W>,
    pub invalid: ValidationWork<W>,
    pub error: ErrorFor<W::Validation, ValidationSlot>,
    pub remaining: PhaseWorkRemaining<W>,
}

macro_rules! project_rejection {
    ($permit:ident, $variant:ident, $evidence:ident, [$($field:ident),+ $(,)?]) => {{
        let (remaining, _) = $permit.into_parts();
        LiveAccountingRejectionEvidence::$variant($evidence {
            $($field,)+
            remaining,
        })
    }};
}

macro_rules! project_rejection_match {
    ($value:expr) => {
        match $value {
            LiveAccountingRejection::Selection {
                prefix,
                permit,
                invalid,
                error,
            } => project_rejection!(
                permit,
                Selection,
                SelectionAccountingRejection,
                [prefix, invalid, error]
            ),
            LiveAccountingRejection::Realization {
                prefix,
                selection,
                permit,
                invalid,
                error,
            } => project_rejection!(
                permit,
                Realization,
                RealizationAccountingRejection,
                [prefix, selection, invalid, error]
            ),
            LiveAccountingRejection::RepairConstruction {
                prefix,
                selection,
                realization,
                permit,
                invalid,
                error,
            } => project_rejection!(
                permit,
                RepairConstruction,
                RepairConstructionAccountingRejection,
                [prefix, selection, realization, invalid, error]
            ),
            LiveAccountingRejection::Backend {
                prefix,
                selection,
                realization,
                repair_construction,
                permit,
                invalid,
                error,
            } => project_rejection!(
                permit,
                Backend,
                BackendAccountingRejection,
                [
                    prefix,
                    selection,
                    realization,
                    repair_construction,
                    invalid,
                    error
                ]
            ),
            LiveAccountingRejection::Materialization {
                prefix,
                selection,
                realization,
                repair_construction,
                backend,
                permit,
                invalid,
                error,
            } => project_rejection!(
                permit,
                Materialization,
                MaterializationAccountingRejection,
                [
                    prefix,
                    selection,
                    realization,
                    repair_construction,
                    backend,
                    invalid,
                    error
                ]
            ),
            LiveAccountingRejection::Evaluation {
                prefix,
                selection,
                realization,
                repair_construction,
                backend,
                materialization,
                permit,
                invalid,
                error,
            } => project_rejection!(
                permit,
                Evaluation,
                EvaluationAccountingRejection,
                [
                    prefix,
                    selection,
                    realization,
                    repair_construction,
                    backend,
                    materialization,
                    invalid,
                    error
                ]
            ),
            LiveAccountingRejection::Validation {
                prefix,
                selection,
                realization,
                repair_construction,
                backend,
                materialization,
                evaluation,
                permit,
                invalid,
                error,
            } => project_rejection!(
                permit,
                Validation,
                ValidationAccountingRejection,
                [
                    prefix,
                    selection,
                    realization,
                    repair_construction,
                    backend,
                    materialization,
                    evaluation,
                    invalid,
                    error
                ]
            ),
        }
    };
}

impl<W: WorkSpec, Prefix> LiveAccountingRejection<'_, W, Prefix> {
    /// Consumes the raw permit and projects only immutable typed evidence.
    pub(crate) fn into_evidence(self) -> LiveAccountingRejectionEvidence<W, Prefix> {
        project_rejection_match!(self)
    }
}
