// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_lns as kernel;

use super::proposal::ProjectedProblem;
use super::work::ProjectedWorkSpec;
use crate::AccountingRejectionEvidence;

pub(super) type ProposalRejection<P> = AccountingRejectionEvidence<
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::SelectionWire,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::RealizationWire,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::RepairWire,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::BackendWire,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::MaterializationWire,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::EvaluationWire,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::ValidationWire,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::ErrorWire,
    <<P as kernel::Problem>::Work as ProjectedWorkSpec>::RemainingWire,
>;

type SelectionWork<P> = kernel::work::PhaseWork<
    <<P as kernel::Problem>::Work as kernel::work::WorkSpec>::Selection,
    kernel::work::SelectionSlot,
>;
type RealizationWork<P> = kernel::work::PhaseWork<
    <<P as kernel::Problem>::Work as kernel::work::WorkSpec>::Realization,
    kernel::work::RealizationSlot,
>;
type RepairWork<P> = kernel::work::PhaseWork<
    <<P as kernel::Problem>::Work as kernel::work::WorkSpec>::RepairConstruction,
    kernel::work::RepairConstructionSlot,
>;
type BackendWork<P> = kernel::work::PhaseWork<
    <<P as kernel::Problem>::Work as kernel::work::WorkSpec>::Backend,
    kernel::work::BackendSlot,
>;
type MaterializationWork<P> = kernel::work::PhaseWork<
    <<P as kernel::Problem>::Work as kernel::work::WorkSpec>::Materialization,
    kernel::work::MaterializationSlot,
>;
type EvaluationWork<P> = kernel::work::PhaseWork<
    <<P as kernel::Problem>::Work as kernel::work::WorkSpec>::Evaluation,
    kernel::work::EvaluationSlot,
>;
type ValidationWork<P> = kernel::work::PhaseWork<
    <<P as kernel::Problem>::Work as kernel::work::WorkSpec>::Validation,
    kernel::work::ValidationSlot,
>;
type RemainingWork<P> = kernel::PhaseWorkRemaining<<P as kernel::Problem>::Work>;
type AccountingError<P> = kernel::work::WorkAccountingError<<P as kernel::Problem>::Work>;

struct SelectionParts<'parts, P: ProjectedProblem> {
    invalid: &'parts SelectionWork<P>,
    error: &'parts AccountingError<P>,
    remaining: &'parts RemainingWork<P>,
}
struct RealizationParts<'parts, P: ProjectedProblem> {
    selection: &'parts SelectionWork<P>,
    invalid: &'parts RealizationWork<P>,
    error: &'parts AccountingError<P>,
    remaining: &'parts RemainingWork<P>,
}
struct RepairParts<'parts, P: ProjectedProblem> {
    selection: &'parts SelectionWork<P>,
    realization: &'parts RealizationWork<P>,
    invalid: &'parts RepairWork<P>,
    error: &'parts AccountingError<P>,
    remaining: &'parts RemainingWork<P>,
}
struct BackendParts<'parts, P: ProjectedProblem> {
    selection: &'parts SelectionWork<P>,
    realization: &'parts RealizationWork<P>,
    repair: &'parts RepairWork<P>,
    invalid: &'parts BackendWork<P>,
    error: &'parts AccountingError<P>,
    remaining: &'parts RemainingWork<P>,
}
struct MaterializationParts<'parts, P: ProjectedProblem> {
    selection: &'parts SelectionWork<P>,
    realization: &'parts RealizationWork<P>,
    repair: &'parts RepairWork<P>,
    backend: &'parts BackendWork<P>,
    invalid: &'parts MaterializationWork<P>,
    error: &'parts AccountingError<P>,
    remaining: &'parts RemainingWork<P>,
}
struct EvaluationParts<'parts, P: ProjectedProblem> {
    selection: &'parts SelectionWork<P>,
    realization: &'parts RealizationWork<P>,
    repair: &'parts RepairWork<P>,
    backend: &'parts BackendWork<P>,
    materialization: &'parts MaterializationWork<P>,
    invalid: &'parts EvaluationWork<P>,
    error: &'parts AccountingError<P>,
    remaining: &'parts RemainingWork<P>,
}
struct ValidationParts<'parts, P: ProjectedProblem> {
    selection: &'parts SelectionWork<P>,
    realization: &'parts RealizationWork<P>,
    repair: &'parts RepairWork<P>,
    backend: &'parts BackendWork<P>,
    materialization: &'parts MaterializationWork<P>,
    evaluation: &'parts EvaluationWork<P>,
    invalid: &'parts ValidationWork<P>,
    error: &'parts AccountingError<P>,
    remaining: &'parts RemainingWork<P>,
}

macro_rules! project_rejection {
    ($value:expr) => {
        match $value {
            kernel::AccountingRejectionFacts::Selection {
                invalid,
                error,
                remaining,
            } => selection::<P>(SelectionParts {
                invalid,
                error,
                remaining,
            }),
            kernel::AccountingRejectionFacts::Realization {
                selection: selection_work,
                invalid,
                error,
                remaining,
            } => realization::<P>(RealizationParts {
                selection: selection_work,
                invalid,
                error,
                remaining,
            }),
            kernel::AccountingRejectionFacts::RepairConstruction {
                selection: selection_work,
                realization: realization_work,
                invalid,
                error,
                remaining,
            } => repair::<P>(RepairParts {
                selection: selection_work,
                realization: realization_work,
                invalid,
                error,
                remaining,
            }),
            kernel::AccountingRejectionFacts::Backend {
                selection: selection_work,
                realization: realization_work,
                repair_construction: repair_work,
                invalid,
                error,
                remaining,
            } => backend::<P>(BackendParts {
                selection: selection_work,
                realization: realization_work,
                repair: repair_work,
                invalid,
                error,
                remaining,
            }),
            kernel::AccountingRejectionFacts::Materialization {
                selection: selection_work,
                realization: realization_work,
                repair_construction: repair_work,
                backend: backend_work,
                invalid,
                error,
                remaining,
            } => materialization::<P>(MaterializationParts {
                selection: selection_work,
                realization: realization_work,
                repair: repair_work,
                backend: backend_work,
                invalid,
                error,
                remaining,
            }),
            kernel::AccountingRejectionFacts::Evaluation {
                selection: selection_work,
                realization: realization_work,
                repair_construction: repair_work,
                backend: backend_work,
                materialization: materialization_work,
                invalid,
                error,
                remaining,
            } => evaluation::<P>(EvaluationParts {
                selection: selection_work,
                realization: realization_work,
                repair: repair_work,
                backend: backend_work,
                materialization: materialization_work,
                invalid,
                error,
                remaining,
            }),
            kernel::AccountingRejectionFacts::Validation {
                selection: selection_work,
                realization: realization_work,
                repair_construction: repair_work,
                backend: backend_work,
                materialization: materialization_work,
                evaluation: evaluation_work,
                invalid,
                error,
                remaining,
            } => validation::<P>(ValidationParts {
                selection: selection_work,
                realization: realization_work,
                repair: repair_work,
                backend: backend_work,
                materialization: materialization_work,
                evaluation: evaluation_work,
                invalid,
                error,
                remaining,
            }),
        }
    };
}

pub(super) fn evidence<P>(value: &kernel::AccountingRejectionFacts<P>) -> ProposalRejection<P>
where
    P: ProjectedProblem,
    P::Work: ProjectedWorkSpec,
{
    project_rejection!(value)
}

fn selection<P: ProjectedProblem>(parts: SelectionParts<'_, P>) -> ProposalRejection<P>
where
    P::Work: ProjectedWorkSpec,
{
    AccountingRejectionEvidence::Selection {
        invalid: P::Work::selection(parts.invalid),
        error: P::Work::error(parts.error),
        remaining: P::Work::remaining(parts.remaining),
    }
}

fn realization<P: ProjectedProblem>(parts: RealizationParts<'_, P>) -> ProposalRejection<P>
where
    P::Work: ProjectedWorkSpec,
{
    AccountingRejectionEvidence::Realization {
        selection: P::Work::selection(parts.selection),
        invalid: P::Work::realization(parts.invalid),
        error: P::Work::error(parts.error),
        remaining: P::Work::remaining(parts.remaining),
    }
}

fn repair<P: ProjectedProblem>(parts: RepairParts<'_, P>) -> ProposalRejection<P>
where
    P::Work: ProjectedWorkSpec,
{
    AccountingRejectionEvidence::RepairConstruction {
        selection: P::Work::selection(parts.selection),
        realization: P::Work::realization(parts.realization),
        invalid: P::Work::repair(parts.invalid),
        error: P::Work::error(parts.error),
        remaining: P::Work::remaining(parts.remaining),
    }
}

fn backend<P: ProjectedProblem>(parts: BackendParts<'_, P>) -> ProposalRejection<P>
where
    P::Work: ProjectedWorkSpec,
{
    AccountingRejectionEvidence::Backend {
        selection: P::Work::selection(parts.selection),
        realization: P::Work::realization(parts.realization),
        repair_construction: P::Work::repair(parts.repair),
        invalid: P::Work::backend(parts.invalid),
        error: P::Work::error(parts.error),
        remaining: P::Work::remaining(parts.remaining),
    }
}

fn materialization<P: ProjectedProblem>(parts: MaterializationParts<'_, P>) -> ProposalRejection<P>
where
    P::Work: ProjectedWorkSpec,
{
    AccountingRejectionEvidence::Materialization {
        selection: P::Work::selection(parts.selection),
        realization: P::Work::realization(parts.realization),
        repair_construction: P::Work::repair(parts.repair),
        backend: P::Work::backend(parts.backend),
        invalid: P::Work::materialization(parts.invalid),
        error: P::Work::error(parts.error),
        remaining: P::Work::remaining(parts.remaining),
    }
}

fn evaluation<P: ProjectedProblem>(parts: EvaluationParts<'_, P>) -> ProposalRejection<P>
where
    P::Work: ProjectedWorkSpec,
{
    AccountingRejectionEvidence::Evaluation {
        selection: P::Work::selection(parts.selection),
        realization: P::Work::realization(parts.realization),
        repair_construction: P::Work::repair(parts.repair),
        backend: P::Work::backend(parts.backend),
        materialization: P::Work::materialization(parts.materialization),
        invalid: P::Work::evaluation(parts.invalid),
        error: P::Work::error(parts.error),
        remaining: P::Work::remaining(parts.remaining),
    }
}

fn validation<P: ProjectedProblem>(parts: ValidationParts<'_, P>) -> ProposalRejection<P>
where
    P::Work: ProjectedWorkSpec,
{
    AccountingRejectionEvidence::Validation {
        selection: P::Work::selection(parts.selection),
        realization: P::Work::realization(parts.realization),
        repair_construction: P::Work::repair(parts.repair),
        backend: P::Work::backend(parts.backend),
        materialization: P::Work::materialization(parts.materialization),
        evaluation: P::Work::evaluation(parts.evaluation),
        invalid: P::Work::validation(parts.invalid),
        error: P::Work::error(parts.error),
        remaining: P::Work::remaining(parts.remaining),
    }
}
