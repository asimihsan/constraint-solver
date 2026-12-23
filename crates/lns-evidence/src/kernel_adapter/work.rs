// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use constraint_solver_lns as kernel;

use crate::{
    EvidenceValue, ExecutionDisposition, LifecyclePhaseEvidence, PhaseAccountingErrorEvidence,
    PhaseUnavailableCause, PhaseWorkEvidence, PhaseWorkOutcome, PhaseWorkRemainingEvidence,
    PhaseWorkVectorEvidence, RunWorkEvidence, TerminalWorkEvidence, TransactionWorkEvidence,
    WorkAccountingErrorEvidence,
};

type PhaseAccountingErrorFor<T, S> = kernel::work::PhaseAccountingError<
    <T as kernel::work::PhaseSpec<S>>::Allowance,
    <T as kernel::work::PhaseSpec<S>>::Used,
    <T as kernel::work::PhaseSpec<S>>::Failure,
    <T as kernel::work::PhaseSpec<S>>::Precondition,
    <T as kernel::work::PhaseSpec<S>>::AccountingError,
>;
type PhaseOutcomeFor<T, S> = kernel::work::PhaseWorkOutcome<
    <T as kernel::work::PhaseSpec<S>>::Used,
    <T as kernel::work::PhaseSpec<S>>::Failure,
    <T as kernel::work::PhaseSpec<S>>::Precondition,
>;
type PhaseWorkEvidenceOutcomeFor<T, S> = PhaseWorkOutcome<
    <<T as kernel::work::PhaseSpec<S>>::Used as EvidenceValue>::Evidence,
    <<T as kernel::work::PhaseSpec<S>>::Failure as EvidenceValue>::Evidence,
    <<T as kernel::work::PhaseSpec<S>>::Precondition as EvidenceValue>::Evidence,
>;

#[doc(hidden)]
pub trait ProjectedPhase<S: kernel::work::PhaseSlot>: kernel::work::PhaseSpec<S> {
    type Wire: Clone + Eq;
    type ErrorWire: Clone + Eq;
    fn project(value: &kernel::work::PhaseWork<Self, S>) -> Self::Wire;
    fn allowance(value: &Self::Allowance) -> <Self::Allowance as EvidenceValue>::Evidence
    where
        Self::Allowance: EvidenceValue;
    fn error(value: &PhaseAccountingErrorFor<Self, S>) -> Self::ErrorWire;
}

impl<T, S> ProjectedPhase<S> for T
where
    S: kernel::work::PhaseSlot,
    T: kernel::work::PhaseSpec<S>,
    T::Allowance: EvidenceValue,
    T::Used: EvidenceValue,
    T::Failure: EvidenceValue,
    T::Precondition: EvidenceValue,
    T::AccountingError: EvidenceValue,
{
    type Wire = PhaseWorkEvidence<
        <T::Allowance as EvidenceValue>::Evidence,
        <T::Used as EvidenceValue>::Evidence,
        <T::Failure as EvidenceValue>::Evidence,
        <T::Precondition as EvidenceValue>::Evidence,
    >;
    type ErrorWire = PhaseAccountingErrorEvidence<
        <T::Allowance as EvidenceValue>::Evidence,
        <T::Used as EvidenceValue>::Evidence,
        <T::Failure as EvidenceValue>::Evidence,
        <T::Precondition as EvidenceValue>::Evidence,
        <T::AccountingError as EvidenceValue>::Evidence,
    >;

    fn project(value: &kernel::work::PhaseWork<Self, S>) -> Self::Wire {
        PhaseWorkEvidence {
            allowance: value.allowance().to_evidence(),
            outcome: outcome::<T, S>(value.outcome()),
        }
    }

    fn allowance(value: &Self::Allowance) -> <Self::Allowance as EvidenceValue>::Evidence {
        value.to_evidence()
    }

    fn error(value: &PhaseAccountingErrorFor<Self, S>) -> Self::ErrorWire {
        match value {
            kernel::work::PhaseAccountingError::AllowanceMismatch { expected, reported } => {
                PhaseAccountingErrorEvidence::AllowanceMismatch {
                    expected: expected.to_evidence(),
                    reported: reported.to_evidence(),
                }
            }
            kernel::work::PhaseAccountingError::InvalidUsed {
                allowance,
                used,
                cause,
            } => PhaseAccountingErrorEvidence::InvalidUsed {
                allowance: allowance.to_evidence(),
                used: used.to_evidence(),
                cause: cause.to_evidence(),
            },
            kernel::work::PhaseAccountingError::FalseAllowanceExhaustion {
                remaining,
                reported,
            } => PhaseAccountingErrorEvidence::FalseAllowanceExhaustion {
                remaining: remaining.to_evidence(),
                reported: outcome::<T, S>(reported),
            },
            kernel::work::PhaseAccountingError::ExhaustedAllowanceHasOutcome {
                remaining,
                reported,
            } => PhaseAccountingErrorEvidence::ExhaustedAllowanceHasOutcome {
                remaining: remaining.to_evidence(),
                reported: outcome::<T, S>(reported),
            },
        }
    }
}

fn outcome<T, S>(value: &PhaseOutcomeFor<T, S>) -> PhaseWorkEvidenceOutcomeFor<T, S>
where
    S: kernel::work::PhaseSlot,
    T: kernel::work::PhaseSpec<S>,
    T::Used: EvidenceValue,
    T::Failure: EvidenceValue,
    T::Precondition: EvidenceValue,
{
    match value {
        kernel::work::PhaseWorkOutcome::Executed { used, disposition } => {
            PhaseWorkOutcome::Executed {
                used: used.to_evidence(),
                disposition: match disposition {
                    kernel::work::ExecutionDisposition::Completed => {
                        ExecutionDisposition::Completed
                    }
                    kernel::work::ExecutionDisposition::Passed => ExecutionDisposition::Passed,
                    kernel::work::ExecutionDisposition::Failed(error) => {
                        ExecutionDisposition::Failed(error.to_evidence())
                    }
                },
            }
        }
        kernel::work::PhaseWorkOutcome::ExecutedUnavailable { used, cause } => {
            PhaseWorkOutcome::ExecutedUnavailable {
                used: used.to_evidence(),
                cause: unavailable_cause::<T, S>(cause),
            }
        }
        kernel::work::PhaseWorkOutcome::Unavailable(cause) => {
            PhaseWorkOutcome::Unavailable(unavailable_cause::<T, S>(cause))
        }
    }
}

fn unavailable_cause<T, S>(
    cause: &kernel::work::PhaseUnavailableCause<T::Precondition>,
) -> PhaseUnavailableCause<<T::Precondition as EvidenceValue>::Evidence>
where
    S: kernel::work::PhaseSlot,
    T: kernel::work::PhaseSpec<S>,
    T::Precondition: EvidenceValue,
{
    match cause {
        kernel::work::PhaseUnavailableCause::AllowanceExhausted => {
            PhaseUnavailableCause::AllowanceExhausted
        }
        kernel::work::PhaseUnavailableCause::PreconditionFailed(error) => {
            PhaseUnavailableCause::PreconditionFailed(error.to_evidence())
        }
        kernel::work::PhaseUnavailableCause::ProtocolRejected(error) => {
            PhaseUnavailableCause::ProtocolRejected(super::protocol(*error))
        }
        kernel::work::PhaseUnavailableCause::BlockedBy(kind) => {
            PhaseUnavailableCause::BlockedBy(super::proposal::phase_kind(*kind))
        }
    }
}

/// Shared work projection assembled from operand-level [`EvidenceValue`] mappings.
pub trait ProjectedWorkSpec: kernel::work::WorkSpec {
    /// Selection-phase wire report.
    type SelectionWire: Clone + Eq;
    /// Realization-phase wire report.
    type RealizationWire: Clone + Eq;
    /// Repair-construction-phase wire report.
    type RepairWire: Clone + Eq;
    /// Backend-phase wire report.
    type BackendWire: Clone + Eq;
    /// Materialization-phase wire report.
    type MaterializationWire: Clone + Eq;
    /// Evaluation-phase wire report.
    type EvaluationWire: Clone + Eq;
    /// Validation-phase wire report.
    type ValidationWire: Clone + Eq;
    /// Complete seven-phase receipt wire value.
    type ReceiptWire: Clone + Eq;
    /// Seven-phase remaining-allowance wire value.
    type RemainingWire: Clone + Eq;
    /// Exact phase-accounting error wire value.
    type ErrorWire: Clone + Eq;

    /// Projects a selection report.
    fn selection(
        value: &kernel::work::PhaseWork<Self::Selection, kernel::work::SelectionSlot>,
    ) -> Self::SelectionWire;
    /// Projects a realization report.
    fn realization(
        value: &kernel::work::PhaseWork<Self::Realization, kernel::work::RealizationSlot>,
    ) -> Self::RealizationWire;
    /// Projects a repair-construction report.
    fn repair(
        value: &kernel::work::PhaseWork<
            Self::RepairConstruction,
            kernel::work::RepairConstructionSlot,
        >,
    ) -> Self::RepairWire;
    /// Projects a backend report.
    fn backend(
        value: &kernel::work::PhaseWork<Self::Backend, kernel::work::BackendSlot>,
    ) -> Self::BackendWire;
    /// Projects a materialization report.
    fn materialization(
        value: &kernel::work::PhaseWork<Self::Materialization, kernel::work::MaterializationSlot>,
    ) -> Self::MaterializationWire;
    /// Projects an evaluation report.
    fn evaluation(
        value: &kernel::work::PhaseWork<Self::Evaluation, kernel::work::EvaluationSlot>,
    ) -> Self::EvaluationWire;
    /// Projects a validation report.
    fn validation(
        value: &kernel::work::PhaseWork<Self::Validation, kernel::work::ValidationSlot>,
    ) -> Self::ValidationWire;
    /// Projects a complete seven-phase receipt.
    fn receipt(value: &kernel::PhaseWorkVector<Self>) -> Self::ReceiptWire;
    /// Projects the exact remaining phase allowances.
    fn remaining(value: &kernel::PhaseWorkRemaining<Self>) -> Self::RemainingWire;
    /// Projects an exact work-accounting error.
    fn error(value: &kernel::work::WorkAccountingError<Self>) -> Self::ErrorWire;
}

impl<W> ProjectedWorkSpec for W
where
    W: kernel::work::WorkSpec,
    W::Selection: ProjectedPhase<kernel::work::SelectionSlot>,
    W::Realization: ProjectedPhase<kernel::work::RealizationSlot>,
    W::RepairConstruction: ProjectedPhase<kernel::work::RepairConstructionSlot>,
    W::Backend: ProjectedPhase<kernel::work::BackendSlot>,
    W::Materialization: ProjectedPhase<kernel::work::MaterializationSlot>,
    W::Evaluation: ProjectedPhase<kernel::work::EvaluationSlot>,
    W::Validation: ProjectedPhase<kernel::work::ValidationSlot>,
    <W::Selection as kernel::work::PhaseSpec<kernel::work::SelectionSlot>>::Allowance: EvidenceValue,
    <W::Realization as kernel::work::PhaseSpec<kernel::work::RealizationSlot>>::Allowance: EvidenceValue,
    <W::RepairConstruction as kernel::work::PhaseSpec<kernel::work::RepairConstructionSlot>>::Allowance: EvidenceValue,
    <W::Backend as kernel::work::PhaseSpec<kernel::work::BackendSlot>>::Allowance: EvidenceValue,
    <W::Materialization as kernel::work::PhaseSpec<kernel::work::MaterializationSlot>>::Allowance: EvidenceValue,
    <W::Evaluation as kernel::work::PhaseSpec<kernel::work::EvaluationSlot>>::Allowance: EvidenceValue,
    <W::Validation as kernel::work::PhaseSpec<kernel::work::ValidationSlot>>::Allowance: EvidenceValue,
{
    type SelectionWire = <W::Selection as ProjectedPhase<kernel::work::SelectionSlot>>::Wire;
    type RealizationWire = <W::Realization as ProjectedPhase<kernel::work::RealizationSlot>>::Wire;
    type RepairWire = <W::RepairConstruction as ProjectedPhase<kernel::work::RepairConstructionSlot>>::Wire;
    type BackendWire = <W::Backend as ProjectedPhase<kernel::work::BackendSlot>>::Wire;
    type MaterializationWire = <W::Materialization as ProjectedPhase<kernel::work::MaterializationSlot>>::Wire;
    type EvaluationWire = <W::Evaluation as ProjectedPhase<kernel::work::EvaluationSlot>>::Wire;
    type ValidationWire = <W::Validation as ProjectedPhase<kernel::work::ValidationSlot>>::Wire;
    type ReceiptWire = PhaseWorkVectorEvidence<Self::SelectionWire, Self::RealizationWire, Self::RepairWire, Self::BackendWire, Self::MaterializationWire, Self::EvaluationWire, Self::ValidationWire>;
    type RemainingWire = PhaseWorkRemainingEvidence<<<W::Selection as kernel::work::PhaseSpec<kernel::work::SelectionSlot>>::Allowance as EvidenceValue>::Evidence, <<W::Realization as kernel::work::PhaseSpec<kernel::work::RealizationSlot>>::Allowance as EvidenceValue>::Evidence, <<W::RepairConstruction as kernel::work::PhaseSpec<kernel::work::RepairConstructionSlot>>::Allowance as EvidenceValue>::Evidence, <<W::Backend as kernel::work::PhaseSpec<kernel::work::BackendSlot>>::Allowance as EvidenceValue>::Evidence, <<W::Materialization as kernel::work::PhaseSpec<kernel::work::MaterializationSlot>>::Allowance as EvidenceValue>::Evidence, <<W::Evaluation as kernel::work::PhaseSpec<kernel::work::EvaluationSlot>>::Allowance as EvidenceValue>::Evidence, <<W::Validation as kernel::work::PhaseSpec<kernel::work::ValidationSlot>>::Allowance as EvidenceValue>::Evidence>;
    type ErrorWire = WorkAccountingErrorEvidence<<W::Selection as ProjectedPhase<kernel::work::SelectionSlot>>::ErrorWire, <W::Realization as ProjectedPhase<kernel::work::RealizationSlot>>::ErrorWire, <W::RepairConstruction as ProjectedPhase<kernel::work::RepairConstructionSlot>>::ErrorWire, <W::Backend as ProjectedPhase<kernel::work::BackendSlot>>::ErrorWire, <W::Materialization as ProjectedPhase<kernel::work::MaterializationSlot>>::ErrorWire, <W::Evaluation as ProjectedPhase<kernel::work::EvaluationSlot>>::ErrorWire, <W::Validation as ProjectedPhase<kernel::work::ValidationSlot>>::ErrorWire>;

    fn selection(
        value: &kernel::work::PhaseWork<W::Selection, kernel::work::SelectionSlot>,
    ) -> Self::SelectionWire {
        W::Selection::project(value)
    }
    fn realization(
        value: &kernel::work::PhaseWork<W::Realization, kernel::work::RealizationSlot>,
    ) -> Self::RealizationWire {
        W::Realization::project(value)
    }
    fn repair(
        value: &kernel::work::PhaseWork<W::RepairConstruction, kernel::work::RepairConstructionSlot>,
    ) -> Self::RepairWire {
        W::RepairConstruction::project(value)
    }
    fn backend(
        value: &kernel::work::PhaseWork<W::Backend, kernel::work::BackendSlot>,
    ) -> Self::BackendWire {
        W::Backend::project(value)
    }
    fn materialization(
        value: &kernel::work::PhaseWork<W::Materialization, kernel::work::MaterializationSlot>,
    ) -> Self::MaterializationWire {
        W::Materialization::project(value)
    }
    fn evaluation(
        value: &kernel::work::PhaseWork<W::Evaluation, kernel::work::EvaluationSlot>,
    ) -> Self::EvaluationWire {
        W::Evaluation::project(value)
    }
    fn validation(
        value: &kernel::work::PhaseWork<W::Validation, kernel::work::ValidationSlot>,
    ) -> Self::ValidationWire {
        W::Validation::project(value)
    }
    fn receipt(value: &kernel::PhaseWorkVector<W>) -> Self::ReceiptWire {
        PhaseWorkVectorEvidence {
            selection: Self::selection(value.selection()),
            realization: Self::realization(value.realization()),
            repair_construction: Self::repair(value.repair_construction()),
            backend: Self::backend(value.backend()),
            materialization: Self::materialization(value.materialization()),
            evaluation: Self::evaluation(value.evaluation()),
            validation: Self::validation(value.validation()),
        }
    }
    fn remaining(value: &kernel::PhaseWorkRemaining<W>) -> Self::RemainingWire {
        PhaseWorkRemainingEvidence {
            selection: W::Selection::allowance(value.selection()),
            realization: W::Realization::allowance(value.realization()),
            repair_construction: W::RepairConstruction::allowance(value.repair_construction()),
            backend: W::Backend::allowance(value.backend()),
            materialization: W::Materialization::allowance(value.materialization()),
            evaluation: W::Evaluation::allowance(value.evaluation()),
            validation: W::Validation::allowance(value.validation()),
        }
    }
    fn error(value: &kernel::work::WorkAccountingError<W>) -> Self::ErrorWire {
        match value {
            kernel::work::WorkAccountingError::Selection(error) => {
                WorkAccountingErrorEvidence::Selection(W::Selection::error(error))
            }
            kernel::work::WorkAccountingError::Realization(error) => {
                WorkAccountingErrorEvidence::Realization(W::Realization::error(error))
            }
            kernel::work::WorkAccountingError::RepairConstruction(error) => {
                WorkAccountingErrorEvidence::RepairConstruction(W::RepairConstruction::error(error))
            }
            kernel::work::WorkAccountingError::Backend(error) => {
                WorkAccountingErrorEvidence::Backend(W::Backend::error(error))
            }
            kernel::work::WorkAccountingError::Materialization(error) => {
                WorkAccountingErrorEvidence::Materialization(W::Materialization::error(error))
            }
            kernel::work::WorkAccountingError::Evaluation(error) => {
                WorkAccountingErrorEvidence::Evaluation(W::Evaluation::error(error))
            }
            kernel::work::WorkAccountingError::Validation(error) => {
                WorkAccountingErrorEvidence::Validation(W::Validation::error(error))
            }
        }
    }
}

/// Selects how a kernel problem's lifecycle work is projected to evidence.
pub trait KernelEvidenceProblem: kernel::Problem + Sized {
    /// Projection used by the generic event-recorder adapter.
    type Projection: KernelEvidenceProjection<Self>;
}
/// Projects engine-owned lifecycle work without requiring kernel serialization.
pub trait KernelEvidenceProjection<P: kernel::Problem> {
    /// Readable, consumer-owned lifecycle wire value.
    type LifecycleWork: Clone + Eq;
    /// Projects run-setup evaluation and the initial phase budget.
    fn start(
        setup: &kernel::EvaluationUsed<P>,
        budget: &kernel::PhaseWorkBudget<P::Work>,
    ) -> Self::LifecycleWork;
    /// Projects one transaction's exact receipt, terminal facts, and remaining work.
    fn transaction(event: &kernel::TransactionEvent<P>) -> Self::LifecycleWork;
    /// Projects terminal budget and remaining-work evidence.
    fn terminal(event: &kernel::TerminalEvent<P>) -> Self::LifecycleWork;
}
/// Shared projector assembled entirely from [`EvidenceValue`] mappings.
pub struct DefaultKernelEvidenceProjection;
/// Lifecycle evidence type selected by a [`KernelEvidenceProblem`].
pub type KernelLifecycleWork<P> =
    <<P as KernelEvidenceProblem>::Projection as KernelEvidenceProjection<P>>::LifecycleWork;

type Lifecycle<P> = LifecyclePhaseEvidence<
    RunWorkEvidence<
        <kernel::EvaluationUsed<P> as EvidenceValue>::Evidence,
        <<P as kernel::Problem>::Work as ProjectedWorkSpec>::RemainingWire,
    >,
    TransactionWorkEvidence<
        <<P as kernel::Problem>::Work as ProjectedWorkSpec>::ReceiptWire,
        super::proposal::ProposalTerminal<P>,
        <<P as kernel::Problem>::Work as ProjectedWorkSpec>::RemainingWire,
    >,
    TerminalWorkEvidence<<<P as kernel::Problem>::Work as ProjectedWorkSpec>::RemainingWire>,
>;

impl<P> KernelEvidenceProjection<P> for DefaultKernelEvidenceProjection
where
    P: super::proposal::ProjectedProblem,
    P::Work: ProjectedWorkSpec,
    kernel::EvaluationUsed<P>: EvidenceValue,
    super::proposal::Arbitration<P>: EvidenceValue,
    super::proposal::SelectionUsed<P>: EvidenceValue,
    super::proposal::CompositionCause<P>: EvidenceValue,
{
    type LifecycleWork = Lifecycle<P>;
    fn start(
        setup: &kernel::EvaluationUsed<P>,
        budget: &kernel::PhaseWorkBudget<P::Work>,
    ) -> Self::LifecycleWork {
        LifecyclePhaseEvidence::Start(RunWorkEvidence {
            setup_evaluation: setup.to_evidence(),
            phase_budget: P::Work::remaining(&budget.remaining()),
        })
    }
    fn transaction(event: &kernel::TransactionEvent<P>) -> Self::LifecycleWork {
        LifecyclePhaseEvidence::Transaction(TransactionWorkEvidence {
            receipt: event.phase_work.as_ref().map(P::Work::receipt),
            terminal: event.terminal.as_ref().map(super::proposal::terminal::<P>),
            remaining: P::Work::remaining(&event.remaining),
        })
    }
    fn terminal(event: &kernel::TerminalEvent<P>) -> Self::LifecycleWork {
        LifecyclePhaseEvidence::Terminal(TerminalWorkEvidence {
            phase_budget: P::Work::remaining(&event.phase_work_budget.remaining()),
            phase_remaining: P::Work::remaining(&event.phase_work_remaining),
        })
    }
}
