// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact allowance validation for structurally blocked suffixes.

use super::{
    BackendSlot, ErrorFor, EvaluationSlot, MaterializationSlot, PhaseAccountingError, PhaseKind,
    PhaseSlot, PhaseSpec, PhaseWork, PhaseWorkRemaining, PhaseWorkVector, RealizationSlot,
    RepairConstructionSlot, ValidationSlot, WorkAccountingError, WorkSpec,
};

fn validate_reported_allowance<P, S>(
    remaining: &P::Allowance,
    report: &PhaseWork<P, S>,
) -> Result<(), ErrorFor<P, S>>
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    if report.allowance() == remaining {
        Ok(())
    } else {
        Err(PhaseAccountingError::AllowanceMismatch {
            expected: remaining.clone(),
            reported: report.allowance().clone(),
        })
    }
}

macro_rules! validate_suffix_allowances {
    ($remaining:expr, $receipt:expr; $(($spec:ident, $slot:ty, $getter:ident, $error:ident)),+ $(,)?) => {{
        $(
            validate_reported_allowance::<W::$spec, $slot>(
                $remaining.$getter(),
                $receipt.$getter(),
            )
            .map_err(WorkAccountingError::$error)?;
        )+
        Ok(())
    }};
}

pub(super) fn validate_blocked_suffix_after<W: WorkSpec>(
    blocker: PhaseKind,
    remaining: &PhaseWorkRemaining<W>,
    receipt: &PhaseWorkVector<W>,
) -> Result<(), WorkAccountingError<W>> {
    match blocker {
        PhaseKind::Selection => validate_suffix_allowances!(
            remaining,
            receipt;
            (Realization, RealizationSlot, realization, Realization),
            (RepairConstruction, RepairConstructionSlot, repair_construction, RepairConstruction),
            (Backend, BackendSlot, backend, Backend),
            (Materialization, MaterializationSlot, materialization, Materialization),
            (Evaluation, EvaluationSlot, evaluation, Evaluation),
            (Validation, ValidationSlot, validation, Validation),
        ),
        PhaseKind::Realization => validate_suffix_allowances!(
            remaining,
            receipt;
            (RepairConstruction, RepairConstructionSlot, repair_construction, RepairConstruction),
            (Backend, BackendSlot, backend, Backend),
            (Materialization, MaterializationSlot, materialization, Materialization),
            (Evaluation, EvaluationSlot, evaluation, Evaluation),
            (Validation, ValidationSlot, validation, Validation),
        ),
        PhaseKind::RepairConstruction => validate_suffix_allowances!(
            remaining,
            receipt;
            (Backend, BackendSlot, backend, Backend),
            (Materialization, MaterializationSlot, materialization, Materialization),
            (Evaluation, EvaluationSlot, evaluation, Evaluation),
            (Validation, ValidationSlot, validation, Validation),
        ),
        PhaseKind::Backend => validate_suffix_allowances!(
            remaining,
            receipt;
            (Materialization, MaterializationSlot, materialization, Materialization),
            (Evaluation, EvaluationSlot, evaluation, Evaluation),
            (Validation, ValidationSlot, validation, Validation),
        ),
        PhaseKind::Materialization => validate_suffix_allowances!(
            remaining,
            receipt;
            (Evaluation, EvaluationSlot, evaluation, Evaluation),
            (Validation, ValidationSlot, validation, Validation),
        ),
        PhaseKind::Evaluation => validate_suffix_allowances!(
            remaining,
            receipt;
            (Validation, ValidationSlot, validation, Validation),
        ),
        PhaseKind::Validation => Ok(()),
    }
}
