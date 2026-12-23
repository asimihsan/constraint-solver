// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Structural validation of the ordered phase suffix.

use super::super::{
    BackendSlot, EvaluationSlot, ExecutionDisposition, MaterializationSlot, PhaseKind, PhaseSlot,
    PhaseSpec, PhaseUnavailableCause, PhaseWorkOutcome, RealizationSlot, RepairConstructionSlot,
    SelectionSlot, ValidationSlot, WorkSpec,
};
use super::{PhaseWorkComponents, WorkPhaseReport, WorkVectorStructureError};

enum PhaseDisposition {
    Completed,
    Passed,
    Failed,
    DirectUnavailable,
    BlockedBy(PhaseKind),
}

struct PhaseState<W: WorkSpec> {
    disposition: PhaseDisposition,
    report: WorkPhaseReport<W>,
}

fn phase_disposition<P, S>(
    outcome: &PhaseWorkOutcome<P::Used, P::Failure, P::Precondition>,
) -> PhaseDisposition
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    match outcome {
        PhaseWorkOutcome::Executed { disposition, .. } => match disposition {
            ExecutionDisposition::Completed => PhaseDisposition::Completed,
            ExecutionDisposition::Passed => PhaseDisposition::Passed,
            ExecutionDisposition::Failed(_) => PhaseDisposition::Failed,
        },
        PhaseWorkOutcome::ExecutedUnavailable { .. } => PhaseDisposition::DirectUnavailable,
        PhaseWorkOutcome::Unavailable(cause) => match cause {
            PhaseUnavailableCause::AllowanceExhausted
            | PhaseUnavailableCause::PreconditionFailed(_)
            | PhaseUnavailableCause::ProtocolRejected(_) => PhaseDisposition::DirectUnavailable,
            PhaseUnavailableCause::BlockedBy(blocker) => PhaseDisposition::BlockedBy(*blocker),
        },
    }
}

fn phase_states<W: WorkSpec>(
    components: &PhaseWorkComponents<W>,
) -> [(PhaseKind, PhaseState<W>); 7] {
    [
        (
            PhaseKind::Selection,
            PhaseState {
                disposition: phase_disposition::<W::Selection, SelectionSlot>(
                    components.selection.outcome(),
                ),
                report: WorkPhaseReport::Selection(components.selection.clone()),
            },
        ),
        (
            PhaseKind::Realization,
            PhaseState {
                disposition: phase_disposition::<W::Realization, RealizationSlot>(
                    components.realization.outcome(),
                ),
                report: WorkPhaseReport::Realization(components.realization.clone()),
            },
        ),
        (
            PhaseKind::RepairConstruction,
            PhaseState {
                disposition: phase_disposition::<W::RepairConstruction, RepairConstructionSlot>(
                    components.repair_construction.outcome(),
                ),
                report: WorkPhaseReport::RepairConstruction(components.repair_construction.clone()),
            },
        ),
        (
            PhaseKind::Backend,
            PhaseState {
                disposition: phase_disposition::<W::Backend, BackendSlot>(
                    components.backend.outcome(),
                ),
                report: WorkPhaseReport::Backend(components.backend.clone()),
            },
        ),
        (
            PhaseKind::Materialization,
            PhaseState {
                disposition: phase_disposition::<W::Materialization, MaterializationSlot>(
                    components.materialization.outcome(),
                ),
                report: WorkPhaseReport::Materialization(components.materialization.clone()),
            },
        ),
        (
            PhaseKind::Evaluation,
            PhaseState {
                disposition: phase_disposition::<W::Evaluation, EvaluationSlot>(
                    components.evaluation.outcome(),
                ),
                report: WorkPhaseReport::Evaluation(components.evaluation.clone()),
            },
        ),
        (
            PhaseKind::Validation,
            PhaseState {
                disposition: phase_disposition::<W::Validation, ValidationSlot>(
                    components.validation.outcome(),
                ),
                report: WorkPhaseReport::Validation(components.validation.clone()),
            },
        ),
    ]
}

pub(super) fn validate_suffixes<W: WorkSpec>(
    components: &PhaseWorkComponents<W>,
) -> Result<(), WorkVectorStructureError<W>> {
    let phases = phase_states(components);
    let mut blocker = None;
    for (phase, state) in phases {
        match (blocker, state.disposition) {
            (None, PhaseDisposition::Completed) => {}
            (
                None,
                PhaseDisposition::Passed
                | PhaseDisposition::Failed
                | PhaseDisposition::DirectUnavailable,
            ) => {
                blocker = Some(phase);
            }
            (None, PhaseDisposition::BlockedBy(_)) => {
                return Err(WorkVectorStructureError::FirstUnavailableIsBlocked {
                    phase,
                    reported: state.report,
                });
            }
            (Some(expected), PhaseDisposition::BlockedBy(reported)) if expected == reported => {}
            (Some(expected_blocker), PhaseDisposition::BlockedBy(_)) => {
                return Err(WorkVectorStructureError::WrongBlockedSuffix {
                    phase,
                    expected_blocker,
                    reported: state.report,
                });
            }
            (Some(expected_blocker), PhaseDisposition::DirectUnavailable) => {
                return Err(WorkVectorStructureError::DirectCauseAfterBlocker {
                    phase,
                    expected_blocker,
                    reported: state.report,
                });
            }
            (
                Some(expected_blocker),
                PhaseDisposition::Completed | PhaseDisposition::Passed | PhaseDisposition::Failed,
            ) => {
                return Err(WorkVectorStructureError::ExecutedAfterBlocker {
                    phase,
                    expected_blocker,
                    reported: state.report,
                });
            }
        }
    }
    Ok(())
}
