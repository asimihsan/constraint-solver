// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Lossless conversion and cloning for accounting-rejection evidence.

use crate::search::Problem;
use crate::work::{
    LiveAccountingRejectionEvidence, PhaseSlot, PhaseSpec, PhaseWork, PhaseWorkOutcome,
    PhaseWorkRemaining, ProtocolRejection, RealizationSlot, SelectionSlot, WorkAccountingError,
    WorkSpec,
};

use super::super::super::ProposalRoot;
use super::AccountingRejectionFacts;

type SelectionWork<P> = PhaseWork<<<P as Problem>::Work as WorkSpec>::Selection, SelectionSlot>;
type RealizationWork<P> =
    PhaseWork<<<P as Problem>::Work as WorkSpec>::Realization, RealizationSlot>;

impl<P: Problem> PartialEq for AccountingRejectionFacts<P> {
    fn eq(&self, other: &Self) -> bool {
        eq_early(self, other)
            .or_else(|| eq_materialization(self, other))
            .or_else(|| eq_late(self, other))
            .unwrap_or(false)
    }
}

fn eq_early<P: Problem>(
    left: &AccountingRejectionFacts<P>,
    right: &AccountingRejectionFacts<P>,
) -> Option<bool> {
    match (left, right) {
        (
            AccountingRejectionFacts::Selection {
                invalid: left_invalid,
                error: left_error,
                remaining: left_remaining,
            },
            AccountingRejectionFacts::Selection {
                invalid: right_invalid,
                error: right_error,
                remaining: right_remaining,
            },
        ) => Some(
            left_invalid == right_invalid
                && left_error == right_error
                && left_remaining == right_remaining,
        ),
        (
            AccountingRejectionFacts::Realization {
                selection: left_selection,
                invalid: left_invalid,
                error: left_error,
                remaining: left_remaining,
            },
            AccountingRejectionFacts::Realization {
                selection: right_selection,
                invalid: right_invalid,
                error: right_error,
                remaining: right_remaining,
            },
        ) => Some(
            left_selection == right_selection
                && left_invalid == right_invalid
                && left_error == right_error
                && left_remaining == right_remaining,
        ),
        (
            AccountingRejectionFacts::RepairConstruction {
                selection: left_selection,
                realization: left_realization,
                invalid: left_invalid,
                error: left_error,
                remaining: left_remaining,
            },
            AccountingRejectionFacts::RepairConstruction {
                selection: right_selection,
                realization: right_realization,
                invalid: right_invalid,
                error: right_error,
                remaining: right_remaining,
            },
        ) => Some(
            left_selection == right_selection
                && left_realization == right_realization
                && left_invalid == right_invalid
                && left_error == right_error
                && left_remaining == right_remaining,
        ),
        (
            AccountingRejectionFacts::Backend {
                selection: left_selection,
                realization: left_realization,
                repair_construction: left_repair,
                invalid: left_invalid,
                error: left_error,
                remaining: left_remaining,
            },
            AccountingRejectionFacts::Backend {
                selection: right_selection,
                realization: right_realization,
                repair_construction: right_repair,
                invalid: right_invalid,
                error: right_error,
                remaining: right_remaining,
            },
        ) => Some(
            left_selection == right_selection
                && left_realization == right_realization
                && left_repair == right_repair
                && left_invalid == right_invalid
                && left_error == right_error
                && left_remaining == right_remaining,
        ),
        _ => None,
    }
}

fn eq_materialization<P: Problem>(
    left: &AccountingRejectionFacts<P>,
    right: &AccountingRejectionFacts<P>,
) -> Option<bool> {
    match (left, right) {
        (
            AccountingRejectionFacts::Materialization {
                selection: left_selection,
                realization: left_realization,
                repair_construction: left_repair,
                backend: left_backend,
                invalid: left_invalid,
                error: left_error,
                remaining: left_remaining,
            },
            AccountingRejectionFacts::Materialization {
                selection: right_selection,
                realization: right_realization,
                repair_construction: right_repair,
                backend: right_backend,
                invalid: right_invalid,
                error: right_error,
                remaining: right_remaining,
            },
        ) => Some(
            left_selection == right_selection
                && left_realization == right_realization
                && left_repair == right_repair
                && left_backend == right_backend
                && left_invalid == right_invalid
                && left_error == right_error
                && left_remaining == right_remaining,
        ),
        _ => None,
    }
}

fn eq_late<P: Problem>(
    left: &AccountingRejectionFacts<P>,
    right: &AccountingRejectionFacts<P>,
) -> Option<bool> {
    match (left, right) {
        (
            AccountingRejectionFacts::Evaluation {
                selection: left_selection,
                realization: left_realization,
                repair_construction: left_repair,
                backend: left_backend,
                materialization: left_materialization,
                invalid: left_invalid,
                error: left_error,
                remaining: left_remaining,
            },
            AccountingRejectionFacts::Evaluation {
                selection: right_selection,
                realization: right_realization,
                repair_construction: right_repair,
                backend: right_backend,
                materialization: right_materialization,
                invalid: right_invalid,
                error: right_error,
                remaining: right_remaining,
            },
        ) => Some(
            left_selection == right_selection
                && left_realization == right_realization
                && left_repair == right_repair
                && left_backend == right_backend
                && left_materialization == right_materialization
                && left_invalid == right_invalid
                && left_error == right_error
                && left_remaining == right_remaining,
        ),
        (
            AccountingRejectionFacts::Validation {
                selection: left_selection,
                realization: left_realization,
                repair_construction: left_repair,
                backend: left_backend,
                materialization: left_materialization,
                evaluation: left_evaluation,
                invalid: left_invalid,
                error: left_error,
                remaining: left_remaining,
            },
            AccountingRejectionFacts::Validation {
                selection: right_selection,
                realization: right_realization,
                repair_construction: right_repair,
                backend: right_backend,
                materialization: right_materialization,
                evaluation: right_evaluation,
                invalid: right_invalid,
                error: right_error,
                remaining: right_remaining,
            },
        ) => Some(
            left_selection == right_selection
                && left_realization == right_realization
                && left_repair == right_repair
                && left_backend == right_backend
                && left_materialization == right_materialization
                && left_evaluation == right_evaluation
                && left_invalid == right_invalid
                && left_error == right_error
                && left_remaining == right_remaining,
        ),
        _ => None,
    }
}

impl<P: Problem> Eq for AccountingRejectionFacts<P> {}

pub(in super::super) fn accounting_rejection<P: Problem>(
    rejection: LiveAccountingRejectionEvidence<P::Work, ProposalRoot<'_, P>>,
    expected: &ProposalRoot<'_, P>,
) -> AccountingRejectionFacts<P> {
    match rejection {
        LiveAccountingRejectionEvidence::Selection(value) => {
            super::consume_root(value.prefix, expected);
            AccountingRejectionFacts::Selection {
                invalid: value.invalid,
                error: WorkAccountingError::Selection(value.error),
                remaining: value.remaining,
            }
        }
        LiveAccountingRejectionEvidence::Realization(value) => {
            super::consume_root(value.prefix, expected);
            AccountingRejectionFacts::Realization {
                selection: value.selection,
                invalid: value.invalid,
                error: WorkAccountingError::Realization(value.error),
                remaining: value.remaining,
            }
        }
        LiveAccountingRejectionEvidence::RepairConstruction(value) => {
            super::consume_root(value.prefix, expected);
            AccountingRejectionFacts::RepairConstruction {
                selection: value.selection,
                realization: value.realization,
                invalid: value.invalid,
                error: WorkAccountingError::RepairConstruction(value.error),
                remaining: value.remaining,
            }
        }
        LiveAccountingRejectionEvidence::Backend(value) => {
            super::consume_root(value.prefix, expected);
            AccountingRejectionFacts::Backend {
                selection: value.selection,
                realization: value.realization,
                repair_construction: value.repair_construction,
                invalid: value.invalid,
                error: WorkAccountingError::Backend(value.error),
                remaining: value.remaining,
            }
        }
        LiveAccountingRejectionEvidence::Materialization(value) => {
            super::consume_root(value.prefix, expected);
            AccountingRejectionFacts::Materialization {
                selection: value.selection,
                realization: value.realization,
                repair_construction: value.repair_construction,
                backend: value.backend,
                invalid: value.invalid,
                error: WorkAccountingError::Materialization(value.error),
                remaining: value.remaining,
            }
        }
        LiveAccountingRejectionEvidence::Evaluation(value) => {
            super::consume_root(value.prefix, expected);
            AccountingRejectionFacts::Evaluation {
                selection: value.selection,
                realization: value.realization,
                repair_construction: value.repair_construction,
                backend: value.backend,
                materialization: value.materialization,
                invalid: value.invalid,
                error: WorkAccountingError::Evaluation(value.error),
                remaining: value.remaining,
            }
        }
        LiveAccountingRejectionEvidence::Validation(value) => {
            super::consume_root(value.prefix, expected);
            AccountingRejectionFacts::Validation {
                selection: value.selection,
                realization: value.realization,
                repair_construction: value.repair_construction,
                backend: value.backend,
                materialization: value.materialization,
                evaluation: value.evaluation,
                invalid: value.invalid,
                error: WorkAccountingError::Validation(value.error),
                remaining: value.remaining,
            }
        }
    }
}

impl<P: Problem> AccountingRejectionFacts<P> {
    pub(crate) fn from_rejection(
        rejection: LiveAccountingRejectionEvidence<P::Work, ProposalRoot<'_, P>>,
        expected: &ProposalRoot<'_, P>,
    ) -> Self {
        accounting_rejection(rejection, expected)
    }

    pub(crate) fn remaining(&self) -> &PhaseWorkRemaining<P::Work> {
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

    pub(crate) fn protocol_rejection(&self) -> Option<ProtocolRejection> {
        match self {
            Self::Selection { invalid, .. } => protocol_from_report(invalid),
            Self::Realization { invalid, .. } => protocol_from_report(invalid),
            Self::RepairConstruction { invalid, .. } => protocol_from_report(invalid),
            Self::Backend { invalid, .. } => protocol_from_report(invalid),
            Self::Materialization { invalid, .. } => protocol_from_report(invalid),
            Self::Evaluation { invalid, .. } => protocol_from_report(invalid),
            Self::Validation { invalid, .. } => protocol_from_report(invalid),
        }
    }
}

fn protocol_from_report<T, S>(report: &PhaseWork<T, S>) -> Option<ProtocolRejection>
where
    T: PhaseSpec<S>,
    S: PhaseSlot,
{
    match report.outcome() {
        PhaseWorkOutcome::ExecutedUnavailable {
            cause: crate::work::PhaseUnavailableCause::ProtocolRejected(cause),
            ..
        }
        | PhaseWorkOutcome::Unavailable(crate::work::PhaseUnavailableCause::ProtocolRejected(
            cause,
        )) => Some(*cause),
        PhaseWorkOutcome::Executed { .. }
        | PhaseWorkOutcome::ExecutedUnavailable { .. }
        | PhaseWorkOutcome::Unavailable(_) => None,
    }
}

impl<P: Problem> Clone for AccountingRejectionFacts<P> {
    fn clone(&self) -> Self {
        match self {
            Self::Selection {
                invalid,
                error,
                remaining,
            } => clone_selection(invalid, error, remaining),
            Self::Realization {
                selection,
                invalid,
                error,
                remaining,
            } => clone_realization(selection, invalid, error, remaining),
            Self::RepairConstruction {
                selection,
                realization,
                invalid,
                error,
                remaining,
            } => Self::RepairConstruction {
                selection: selection.clone(),
                realization: realization.clone(),
                invalid: invalid.clone(),
                error: error.clone(),
                remaining: remaining.clone(),
            },
            Self::Backend {
                selection,
                realization,
                repair_construction,
                invalid,
                error,
                remaining,
            } => Self::Backend {
                selection: selection.clone(),
                realization: realization.clone(),
                repair_construction: repair_construction.clone(),
                invalid: invalid.clone(),
                error: error.clone(),
                remaining: remaining.clone(),
            },
            Self::Materialization {
                selection,
                realization,
                repair_construction,
                backend,
                invalid,
                error,
                remaining,
            } => Self::Materialization {
                selection: selection.clone(),
                realization: realization.clone(),
                repair_construction: repair_construction.clone(),
                backend: backend.clone(),
                invalid: invalid.clone(),
                error: error.clone(),
                remaining: remaining.clone(),
            },
            Self::Evaluation {
                selection,
                realization,
                repair_construction,
                backend,
                materialization,
                invalid,
                error,
                remaining,
            } => Self::Evaluation {
                selection: selection.clone(),
                realization: realization.clone(),
                repair_construction: repair_construction.clone(),
                backend: backend.clone(),
                materialization: materialization.clone(),
                invalid: invalid.clone(),
                error: error.clone(),
                remaining: remaining.clone(),
            },
            Self::Validation {
                selection,
                realization,
                repair_construction,
                backend,
                materialization,
                evaluation,
                invalid,
                error,
                remaining,
            } => Self::Validation {
                selection: selection.clone(),
                realization: realization.clone(),
                repair_construction: repair_construction.clone(),
                backend: backend.clone(),
                materialization: materialization.clone(),
                evaluation: evaluation.clone(),
                invalid: invalid.clone(),
                error: error.clone(),
                remaining: remaining.clone(),
            },
        }
    }
}

fn clone_selection<P: Problem>(
    invalid: &SelectionWork<P>,
    error: &WorkAccountingError<P::Work>,
    remaining: &PhaseWorkRemaining<P::Work>,
) -> AccountingRejectionFacts<P> {
    AccountingRejectionFacts::Selection {
        invalid: invalid.clone(),
        error: error.clone(),
        remaining: remaining.clone(),
    }
}

fn clone_realization<P: Problem>(
    selection: &SelectionWork<P>,
    invalid: &RealizationWork<P>,
    error: &WorkAccountingError<P::Work>,
    remaining: &PhaseWorkRemaining<P::Work>,
) -> AccountingRejectionFacts<P> {
    AccountingRejectionFacts::Realization {
        selection: selection.clone(),
        invalid: invalid.clone(),
        error: error.clone(),
        remaining: remaining.clone(),
    }
}
