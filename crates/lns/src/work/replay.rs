// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! The single checked generic phase-work transition.

#[path = "replay/suffix.rs"]
mod suffix;

use std::fmt;

use super::ledger::{PhaseWorkBudget, PhaseWorkRemaining, PhaseWorkVector};
use super::{
    BackendSlot, EvaluationSlot, MaterializationSlot, PhaseKind, PhaseSlot, PhaseSpec,
    PhaseUnavailableCause, PhaseWork, PhaseWorkOutcome, RealizationSlot, RepairConstructionSlot,
    SelectionSlot, ValidationSlot, WorkSpec,
};

/// Typed accounting details for one phase.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PhaseAccountingError<Allowance, Used, Failure, Precondition, Cause> {
    /// The receipt repeated an allowance different from the replay cursor.
    AllowanceMismatch {
        /// Allowance owned by the last valid replay state.
        expected: Allowance,
        /// Allowance claimed by the receipt.
        reported: Allowance,
    },
    /// Executed work could not be subtracted componentwise.
    InvalidUsed {
        /// Authoritative allowance at phase start.
        allowance: Allowance,
        /// Exact executed work claimed by the receipt.
        used: Used,
        /// Phase-owned componentwise accounting diagnosis.
        cause: Cause,
    },
    /// The receipt claimed exhaustion even though the phase could start.
    FalseAllowanceExhaustion {
        /// Authoritative non-exhausted allowance.
        remaining: Allowance,
        /// The complete reported outcome that falsely claimed exhaustion.
        reported: PhaseWorkOutcome<Used, Failure, Precondition>,
    },
    /// An exhausted allowance reported anything other than the exact typed
    /// `Unavailable(AllowanceExhausted)` outcome.
    ExhaustedAllowanceHasOutcome {
        /// Authoritative exhausted allowance.
        remaining: Allowance,
        /// The complete reported outcome that violated exhaustion semantics.
        reported: PhaseWorkOutcome<Used, Failure, Precondition>,
    },
}

impl<A, U, F, P, C> fmt::Display for PhaseAccountingError<A, U, F, P, C>
where
    A: fmt::Debug,
    U: fmt::Debug,
    F: fmt::Debug,
    P: fmt::Debug,
    C: fmt::Debug,
{
    #[expect(
        clippy::use_debug,
        reason = "phase operands require Debug but not an unrelated presentation contract"
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AllowanceMismatch { expected, reported } => write!(
                f,
                "allowance mismatch: expected {expected:?}, reported {reported:?}"
            ),
            Self::InvalidUsed {
                allowance,
                used,
                cause,
            } => write!(
                f,
                "invalid used work {used:?} against allowance {allowance:?}: {cause:?}"
            ),
            Self::FalseAllowanceExhaustion {
                remaining,
                reported,
            } => write!(
                f,
                "allowance exhaustion claimed for startable remaining work {remaining:?}: {reported:?}"
            ),
            Self::ExhaustedAllowanceHasOutcome {
                remaining,
                reported,
            } => write!(
                f,
                "exhausted remaining work {remaining:?} reported {reported:?} instead of unavailable"
            ),
        }
    }
}

impl<A, U, F, P, C> std::error::Error for PhaseAccountingError<A, U, F, P, C>
where
    A: fmt::Debug,
    U: fmt::Debug,
    F: fmt::Debug,
    P: fmt::Debug,
    C: fmt::Debug,
{
}

pub(super) type ErrorFor<P, S> = PhaseAccountingError<
    <P as PhaseSpec<S>>::Allowance,
    <P as PhaseSpec<S>>::Used,
    <P as PhaseSpec<S>>::Failure,
    <P as PhaseSpec<S>>::Precondition,
    <P as PhaseSpec<S>>::AccountingError,
>;

/// A heterogeneous accounting error retaining exact phase-specific operands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WorkAccountingError<W: WorkSpec> {
    /// Selection accounting failed.
    Selection(ErrorFor<W::Selection, SelectionSlot>),
    /// Realization accounting failed.
    Realization(ErrorFor<W::Realization, RealizationSlot>),
    /// Repair-construction accounting failed.
    RepairConstruction(ErrorFor<W::RepairConstruction, RepairConstructionSlot>),
    /// Backend accounting failed.
    Backend(ErrorFor<W::Backend, BackendSlot>),
    /// Materialization accounting failed.
    Materialization(ErrorFor<W::Materialization, MaterializationSlot>),
    /// Evaluation accounting failed.
    Evaluation(ErrorFor<W::Evaluation, EvaluationSlot>),
    /// Final-validation accounting failed.
    Validation(ErrorFor<W::Validation, ValidationSlot>),
}

impl<W: WorkSpec> fmt::Display for WorkAccountingError<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Selection(error) => write!(f, "selection: {error}"),
            Self::Realization(error) => write!(f, "realization: {error}"),
            Self::RepairConstruction(error) => write!(f, "repair construction: {error}"),
            Self::Backend(error) => write!(f, "backend: {error}"),
            Self::Materialization(error) => write!(f, "materialization: {error}"),
            Self::Evaluation(error) => write!(f, "evaluation: {error}"),
            Self::Validation(error) => write!(f, "validation: {error}"),
        }
    }
}

impl<W: WorkSpec> std::error::Error for WorkAccountingError<W> {}

/// A replay cursor. Invalid reports leave the cursor at its last valid state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CheckedPhaseWorkReplay<W: WorkSpec> {
    remaining: PhaseWorkRemaining<W>,
}

impl<W: WorkSpec> CheckedPhaseWorkReplay<W> {
    /// Starts replay from exact named allowances.
    #[must_use]
    pub fn new(budget: &PhaseWorkBudget<W>) -> Self {
        Self {
            remaining: budget.remaining(),
        }
    }

    /// Returns the last valid remaining vector.
    #[must_use]
    pub const fn remaining(&self) -> &PhaseWorkRemaining<W> {
        &self.remaining
    }

    /// Applies one structurally valid receipt through the common transition.
    pub fn apply(&mut self, receipt: &PhaseWorkVector<W>) -> Result<(), WorkAccountingError<W>> {
        let selection = apply_component::<W::Selection, SelectionSlot>(
            self.remaining.selection(),
            receipt.selection(),
        )
        .map_err(WorkAccountingError::Selection)?;
        self.remaining.set_selection(selection);
        if !report_completed::<W::Selection, SelectionSlot>(receipt.selection()) {
            return suffix::validate_blocked_suffix_after(
                PhaseKind::Selection,
                &self.remaining,
                receipt,
            );
        }

        let realization = apply_component::<W::Realization, RealizationSlot>(
            self.remaining.realization(),
            receipt.realization(),
        )
        .map_err(WorkAccountingError::Realization)?;
        self.remaining.set_realization(realization);
        if !report_completed::<W::Realization, RealizationSlot>(receipt.realization()) {
            return suffix::validate_blocked_suffix_after(
                PhaseKind::Realization,
                &self.remaining,
                receipt,
            );
        }

        let repair_construction = apply_component::<W::RepairConstruction, RepairConstructionSlot>(
            self.remaining.repair_construction(),
            receipt.repair_construction(),
        )
        .map_err(WorkAccountingError::RepairConstruction)?;
        self.remaining.set_repair_construction(repair_construction);
        if !report_completed::<W::RepairConstruction, RepairConstructionSlot>(
            receipt.repair_construction(),
        ) {
            return suffix::validate_blocked_suffix_after(
                PhaseKind::RepairConstruction,
                &self.remaining,
                receipt,
            );
        }

        let backend =
            apply_component::<W::Backend, BackendSlot>(self.remaining.backend(), receipt.backend())
                .map_err(WorkAccountingError::Backend)?;
        self.remaining.set_backend(backend);
        if !report_completed::<W::Backend, BackendSlot>(receipt.backend()) {
            return suffix::validate_blocked_suffix_after(
                PhaseKind::Backend,
                &self.remaining,
                receipt,
            );
        }

        let materialization = apply_component::<W::Materialization, MaterializationSlot>(
            self.remaining.materialization(),
            receipt.materialization(),
        )
        .map_err(WorkAccountingError::Materialization)?;
        self.remaining.set_materialization(materialization);
        if !report_completed::<W::Materialization, MaterializationSlot>(receipt.materialization()) {
            return suffix::validate_blocked_suffix_after(
                PhaseKind::Materialization,
                &self.remaining,
                receipt,
            );
        }

        let evaluation = apply_component::<W::Evaluation, EvaluationSlot>(
            self.remaining.evaluation(),
            receipt.evaluation(),
        )
        .map_err(WorkAccountingError::Evaluation)?;
        self.remaining.set_evaluation(evaluation);
        if !report_completed::<W::Evaluation, EvaluationSlot>(receipt.evaluation()) {
            return suffix::validate_blocked_suffix_after(
                PhaseKind::Evaluation,
                &self.remaining,
                receipt,
            );
        }

        let validation = apply_component::<W::Validation, ValidationSlot>(
            self.remaining.validation(),
            receipt.validation(),
        )
        .map_err(WorkAccountingError::Validation)?;
        self.remaining.set_validation(validation);
        Ok(())
    }
}

fn report_completed<P, S>(report: &PhaseWork<P, S>) -> bool
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    matches!(
        report.outcome(),
        PhaseWorkOutcome::Executed {
            disposition: super::ExecutionDisposition::Completed,
            ..
        }
    )
}

pub(super) fn apply_component<P, S>(
    remaining: &P::Allowance,
    report: &PhaseWork<P, S>,
) -> Result<P::Allowance, ErrorFor<P, S>>
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    let outcome = report.outcome();
    if report.allowance() != remaining {
        return Err(PhaseAccountingError::AllowanceMismatch {
            expected: remaining.clone(),
            reported: report.allowance().clone(),
        });
    }
    if P::allowance_exhausted(remaining) {
        return if matches!(
            outcome,
            PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::AllowanceExhausted)
        ) {
            Ok(remaining.clone())
        } else {
            Err(PhaseAccountingError::ExhaustedAllowanceHasOutcome {
                remaining: remaining.clone(),
                reported: outcome.clone(),
            })
        };
    }
    match outcome {
        PhaseWorkOutcome::Executed { used, .. }
        | PhaseWorkOutcome::ExecutedUnavailable { used, .. } => {
            P::checked_remaining(remaining, used).map_err(|cause| {
                PhaseAccountingError::InvalidUsed {
                    allowance: remaining.clone(),
                    used: used.clone(),
                    cause,
                }
            })
        }
        PhaseWorkOutcome::Unavailable(PhaseUnavailableCause::AllowanceExhausted) => {
            Err(PhaseAccountingError::FalseAllowanceExhaustion {
                remaining: remaining.clone(),
                reported: outcome.clone(),
            })
        }
        PhaseWorkOutcome::Unavailable(
            PhaseUnavailableCause::PreconditionFailed(_)
            | PhaseUnavailableCause::ProtocolRejected(_)
            | PhaseUnavailableCause::BlockedBy(_),
        ) => Ok(remaining.clone()),
    }
}
