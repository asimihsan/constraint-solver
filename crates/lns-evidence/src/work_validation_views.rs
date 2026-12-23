// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Dynamic views over counted receipts and retained accounting authorities.

use super::{
    CountedAccountingErrorView, CountedPhaseReport, CountedReceipt, CountedRemaining, PhaseKind,
};
use crate::AccountingRejectionEvidence;

/// Visits all seven reports of a projected receipt in phase order.
pub trait CountedReceiptView {
    /// Visits each report without changing its typed wire value.
    fn visit(&self, visitor: &mut dyn FnMut(PhaseKind, &dyn CountedPhaseReport));
}

impl<F1, F2, F3, F4, F5, F6, F7, C1, C2, C3, C4, C5, C6, C7> CountedReceiptView
    for CountedReceipt<F1, F2, F3, F4, F5, F6, F7, C1, C2, C3, C4, C5, C6, C7>
where
    F1: 'static + Eq,
    F2: 'static + Eq,
    F3: 'static + Eq,
    F4: 'static + Eq,
    F5: 'static + Eq,
    F6: 'static + Eq,
    F7: 'static + Eq,
    C1: 'static + Eq,
    C2: 'static + Eq,
    C3: 'static + Eq,
    C4: 'static + Eq,
    C5: 'static + Eq,
    C6: 'static + Eq,
    C7: 'static + Eq,
{
    fn visit(&self, visitor: &mut dyn FnMut(PhaseKind, &dyn CountedPhaseReport)) {
        visitor(PhaseKind::Selection, &self.selection);
        visitor(PhaseKind::Realization, &self.realization);
        visitor(PhaseKind::RepairConstruction, &self.repair_construction);
        visitor(PhaseKind::Backend, &self.backend);
        visitor(PhaseKind::Materialization, &self.materialization);
        visitor(PhaseKind::Evaluation, &self.evaluation);
        visitor(PhaseKind::Validation, &self.validation);
    }
}

/// Visits lossless reports retained by an accounting rejection.
pub trait CountedAccountingRejectionView {
    /// Last-valid remaining allowances retained by the rejection.
    fn remaining(&self) -> &CountedRemaining;
    /// Phase whose report was invalid.
    fn invalid_phase(&self) -> PhaseKind;
    /// Visits every prior report and then the invalid report.
    fn visit(&self, visitor: &mut dyn FnMut(PhaseKind, &dyn CountedPhaseReport));
    /// Exact heterogeneous accounting error retained by the authority.
    fn accounting_error(&self) -> &dyn CountedAccountingErrorView;
    /// Exact executed protocol rejection retained by the invalid report.
    fn invalid_protocol_rejection(&self) -> Option<crate::ProtocolRejection> {
        let invalid_phase = self.invalid_phase();
        let mut result = None;
        self.visit(&mut |phase, report| {
            if phase == invalid_phase
                && let super::CountedPhaseOutcome::ExecutedUnavailable {
                    cause: super::CountedUnavailableCause::ProtocolRejected(cause),
                    ..
                } = report.outcome()
            {
                result = Some(cause);
            }
        });
        result
    }
}

impl<S, R, C, B, M, E, V, C1, C2, C3, C4, C5, C6, C7, Error> CountedAccountingRejectionView
    for AccountingRejectionEvidence<
        super::CountedReport<S, C1>,
        super::CountedReport<R, C2>,
        super::CountedReport<C, C3>,
        super::CountedReport<B, C4>,
        super::CountedReport<M, C5>,
        super::CountedReport<E, C6>,
        super::CountedReport<V, C7>,
        Error,
        CountedRemaining,
    >
where
    S: 'static + Eq,
    R: 'static + Eq,
    C: 'static + Eq,
    B: 'static + Eq,
    M: 'static + Eq,
    E: 'static + Eq,
    V: 'static + Eq,
    C1: 'static + Eq,
    C2: 'static + Eq,
    C3: 'static + Eq,
    C4: 'static + Eq,
    C5: 'static + Eq,
    C6: 'static + Eq,
    C7: 'static + Eq,
    Error: CountedAccountingErrorView + Eq,
{
    fn remaining(&self) -> &CountedRemaining {
        match self {
            Self::Selection { remaining, .. }
            | Self::Realization { remaining, .. }
            | Self::RepairConstruction { remaining, .. }
            | Self::Backend { remaining, .. }
            | Self::Materialization { remaining, .. }
            | Self::Evaluation { remaining, .. }
            | Self::Validation { remaining, .. } => remaining,
        }
    }

    fn invalid_phase(&self) -> PhaseKind {
        match self {
            Self::Selection { .. } => PhaseKind::Selection,
            Self::Realization { .. } => PhaseKind::Realization,
            Self::RepairConstruction { .. } => PhaseKind::RepairConstruction,
            Self::Backend { .. } => PhaseKind::Backend,
            Self::Materialization { .. } => PhaseKind::Materialization,
            Self::Evaluation { .. } => PhaseKind::Evaluation,
            Self::Validation { .. } => PhaseKind::Validation,
        }
    }

    fn visit(&self, visitor: &mut dyn FnMut(PhaseKind, &dyn CountedPhaseReport)) {
        match self {
            Self::Selection { invalid, .. } => visitor(PhaseKind::Selection, invalid),
            Self::Realization {
                selection, invalid, ..
            } => {
                visitor(PhaseKind::Selection, selection);
                visitor(PhaseKind::Realization, invalid);
            }
            Self::RepairConstruction {
                selection,
                realization,
                invalid,
                ..
            } => {
                visitor(PhaseKind::Selection, selection);
                visitor(PhaseKind::Realization, realization);
                visitor(PhaseKind::RepairConstruction, invalid);
            }
            Self::Backend {
                selection,
                realization,
                repair_construction,
                invalid,
                ..
            } => {
                visitor(PhaseKind::Selection, selection);
                visitor(PhaseKind::Realization, realization);
                visitor(PhaseKind::RepairConstruction, repair_construction);
                visitor(PhaseKind::Backend, invalid);
            }
            Self::Materialization {
                selection,
                realization,
                repair_construction,
                backend,
                invalid,
                ..
            } => {
                visitor(PhaseKind::Selection, selection);
                visitor(PhaseKind::Realization, realization);
                visitor(PhaseKind::RepairConstruction, repair_construction);
                visitor(PhaseKind::Backend, backend);
                visitor(PhaseKind::Materialization, invalid);
            }
            Self::Evaluation {
                selection,
                realization,
                repair_construction,
                backend,
                materialization,
                invalid,
                ..
            } => {
                visitor(PhaseKind::Selection, selection);
                visitor(PhaseKind::Realization, realization);
                visitor(PhaseKind::RepairConstruction, repair_construction);
                visitor(PhaseKind::Backend, backend);
                visitor(PhaseKind::Materialization, materialization);
                visitor(PhaseKind::Evaluation, invalid);
            }
            Self::Validation {
                selection,
                realization,
                repair_construction,
                backend,
                materialization,
                evaluation,
                invalid,
                ..
            } => {
                visitor(PhaseKind::Selection, selection);
                visitor(PhaseKind::Realization, realization);
                visitor(PhaseKind::RepairConstruction, repair_construction);
                visitor(PhaseKind::Backend, backend);
                visitor(PhaseKind::Materialization, materialization);
                visitor(PhaseKind::Evaluation, evaluation);
                visitor(PhaseKind::Validation, invalid);
            }
        }
    }

    fn accounting_error(&self) -> &dyn CountedAccountingErrorView {
        match self {
            Self::Selection { error, .. }
            | Self::Realization { error, .. }
            | Self::RepairConstruction { error, .. }
            | Self::Backend { error, .. }
            | Self::Materialization { error, .. }
            | Self::Evaluation { error, .. }
            | Self::Validation { error, .. } => error,
        }
    }
}
