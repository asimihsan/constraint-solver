// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Private consuming typestate for live phase work.
//!
//! A live stage owns the exact producer prefix and the one permit for the
//! current phase. There is no runtime stage enum: each successful transition
//! names its only legal successor. Decoded receipts remain in `replay` and do
//! not share the live construction surface.

use super::super::WorkPermitBinding;
use super::ledger::{
    BackendWork, EvaluationWork, MaterializationWork, PhasePermitSpec, PhaseWorkPermit,
    PhaseWorkRemaining, PhaseWorkVector, RealizationWork, RepairWork, SelectionWork,
};
use super::replay::apply_component;
use super::{
    BackendSlot, EvaluationSlot, MaterializationSlot, PhaseKind, PhaseSpec, PhaseUnavailableCause,
    PhaseWork, ProtocolRejection, RealizationSlot, RepairConstructionSlot, SelectionSlot,
    ValidationSlot, WorkSpec,
};

/// A stopped live transaction with a complete typed receipt and remaining
/// allowances. The producer prefix is retained for the caller's terminal path.
pub(crate) struct LivePhaseStop<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub receipt: PhaseWorkVector<W>,
    pub remaining: PhaseWorkRemaining<W>,
}

#[path = "live/rejection.rs"]
#[doc(hidden)]
pub mod rejection;
pub(crate) use rejection::{LiveAccountingRejection, LiveAccountingRejectionEvidence};
use rejection::{RawAccountingRejection, RejectedPermit};

type ChargedPhase<'run, W, S> = (
    PhaseWorkRemaining<W>,
    &'run WorkPermitBinding,
    PhaseWork<<S as PhasePermitSpec<W>>::Spec, S>,
);

fn charge<W, S>(
    permit: PhaseWorkPermit<'_, W, S>,
    receipt: super::PhaseWork<S::Spec, S>,
) -> Result<ChargedPhase<'_, W, S>, RawAccountingRejection<'_, W, S>>
where
    W: WorkSpec,
    S: PhasePermitSpec<W>,
{
    let next_allowance =
        match apply_component::<S::Spec, S>(permit.remaining().allowance_for::<S>(), &receipt) {
            Ok(next) => next,
            Err(error) => {
                return Err(RawAccountingRejection {
                    permit,
                    invalid: receipt,
                    error,
                });
            }
        };
    let (mut remaining, binding) = permit.into_parts();
    S::set_allowance(&mut remaining, next_allowance);
    Ok((remaining, binding, receipt))
}

trait RemainingAllowance<W: WorkSpec> {
    fn allowance_for<S: PhasePermitSpec<W>>(&self) -> &<S::Spec as PhaseSpec<S>>::Allowance;
}

impl<W: WorkSpec> RemainingAllowance<W> for PhaseWorkRemaining<W> {
    fn allowance_for<S: PhasePermitSpec<W>>(&self) -> &<S::Spec as PhaseSpec<S>>::Allowance {
        S::allowance(self)
    }
}

fn next_exhausted<W, S>(remaining: &PhaseWorkRemaining<W>) -> bool
where
    W: WorkSpec,
    S: PhasePermitSpec<W>,
{
    <S::Spec as PhaseSpec<S>>::allowance_exhausted(S::allowance(remaining))
}

#[path = "live/stops.rs"]
mod stops;
use stops::{
    ProtocolAfterMaterialization, StopBackend, StopEvaluation, StopMaterialization,
    StopRealization, StopRepairConstruction, StopSelection, exhausted,
    protocol_after_materialization, protocol_after_realization, stop_backend, stop_evaluation,
    stop_materialization, stop_realization, stop_repair_construction, stop_selection,
};

#[cfg(test)]
#[path = "live/tests.rs"]
mod tests;

#[path = "live/evaluation.rs"]
mod evaluation;
#[path = "live/selection.rs"]
mod selection;
#[path = "live/validation.rs"]
mod validation;

pub(crate) struct SelectionStage<'run, W: WorkSpec, Prefix> {
    prefix: Prefix,
    permit: PhaseWorkPermit<'run, W, SelectionSlot>,
}
pub(crate) struct RealizationStage<'run, W: WorkSpec, Prefix> {
    prefix: Prefix,
    selection: SelectionWork<W>,
    permit: PhaseWorkPermit<'run, W, RealizationSlot>,
}
pub(crate) struct RepairConstructionStage<'run, W: WorkSpec, Prefix> {
    prefix: Prefix,
    selection: SelectionWork<W>,
    realization: RealizationWork<W>,
    permit: PhaseWorkPermit<'run, W, RepairConstructionSlot>,
}
pub(crate) struct BackendStage<'run, W: WorkSpec, Prefix> {
    prefix: Prefix,
    selection: SelectionWork<W>,
    realization: RealizationWork<W>,
    repair_construction: RepairWork<W>,
    permit: PhaseWorkPermit<'run, W, BackendSlot>,
}
pub(crate) struct MaterializationStage<'run, W: WorkSpec, Prefix> {
    prefix: Prefix,
    selection: SelectionWork<W>,
    realization: RealizationWork<W>,
    repair_construction: RepairWork<W>,
    backend: BackendWork<W>,
    permit: PhaseWorkPermit<'run, W, MaterializationSlot>,
}
pub(crate) struct EvaluationStage<'run, W: WorkSpec, Prefix> {
    prefix: Prefix,
    selection: SelectionWork<W>,
    realization: RealizationWork<W>,
    repair_construction: RepairWork<W>,
    backend: BackendWork<W>,
    materialization: MaterializationWork<W>,
    permit: PhaseWorkPermit<'run, W, EvaluationSlot>,
}
pub(crate) struct ValidationStage<'run, W: WorkSpec, Prefix> {
    prefix: Prefix,
    selection: SelectionWork<W>,
    realization: RealizationWork<W>,
    repair_construction: RepairWork<W>,
    backend: BackendWork<W>,
    materialization: MaterializationWork<W>,
    evaluation: EvaluationWork<W>,
    permit: PhaseWorkPermit<'run, W, ValidationSlot>,
}

pub(crate) enum SelectionStart<'run, W: WorkSpec, Prefix> {
    Ready(SelectionStage<'run, W, Prefix>),
    Stopped(LivePhaseStop<W, Prefix>),
}
pub(crate) enum SelectionTransition<'run, W: WorkSpec, Prefix> {
    Advanced(RealizationStage<'run, W, Prefix>),
    Stopped(LivePhaseStop<W, Prefix>),
}
pub(crate) enum RealizationTransition<'run, W: WorkSpec, Prefix> {
    Advanced(RepairConstructionStage<'run, W, Prefix>),
    Stopped(LivePhaseStop<W, Prefix>),
}
pub(crate) enum RepairConstructionTransition<'run, W: WorkSpec, Prefix> {
    Advanced(BackendStage<'run, W, Prefix>),
    Stopped(LivePhaseStop<W, Prefix>),
}
pub(crate) enum BackendTransition<'run, W: WorkSpec, Prefix> {
    Advanced(MaterializationStage<'run, W, Prefix>),
    Stopped(LivePhaseStop<W, Prefix>),
}
pub(crate) enum MaterializationTransition<'run, W: WorkSpec, Prefix> {
    Advanced(EvaluationStage<'run, W, Prefix>),
    Stopped(LivePhaseStop<W, Prefix>),
}
pub(crate) enum EvaluationTransition<'run, W: WorkSpec, Prefix> {
    Advanced(ValidationStage<'run, W, Prefix>),
    Stopped(LivePhaseStop<W, Prefix>),
}
pub(crate) enum ValidationTransition<W: WorkSpec, Prefix> {
    Completed(LivePhaseStop<W, Prefix>),
}

pub(crate) fn start<W: WorkSpec, Prefix>(
    prefix: Prefix,
    remaining: PhaseWorkRemaining<W>,
    binding: &WorkPermitBinding,
) -> SelectionStart<'_, W, Prefix> {
    if next_exhausted::<W, SelectionSlot>(&remaining) {
        let selection = exhausted::<W::Selection, SelectionSlot>(remaining.selection());
        return SelectionStart::Stopped(stop_selection(StopSelection {
            prefix,
            remaining,
            selection,
            blocker: PhaseKind::Selection,
        }));
    }
    SelectionStart::Ready(SelectionStage {
        prefix,
        permit: PhaseWorkPermit::mint(remaining, binding),
    })
}

macro_rules! stage_methods {
    (
        $stage:ident => $transition:ident -> $next_stage:ident,
        current: $slot:ident / $spec:ident / $field:ident / $kind:ident,
        prior: [$($prior:ident),* $(,)?],
        next: $next_slot:ident / $next_kind:ident / $stop:ident / $stop_input:ident,
        rejection: $rejection:ident
    ) => {
        impl<'run, W: WorkSpec, Prefix> $stage<'run, W, Prefix> {
            pub(crate) fn complete(
                self,
                used: <W::$spec as PhaseSpec<$slot>>::Used,
                ) -> Result<$transition<'run, W, Prefix>, LiveAccountingRejection<'run, W, Prefix>> {
                let Self { prefix, $($prior,)* permit } = self;
                let allowance = permit.allowance().clone();
                let report = PhaseWork::decode_completed(allowance, used);
                let (remaining, binding, accounted_report) = match charge(permit, report) {
                    Ok(parts) => parts,
                    Err(RawAccountingRejection { permit: rejected_permit, invalid, error }) => {
                        return Err(LiveAccountingRejection::$rejection {
                            prefix,
                            $($prior,)*
                            permit: RejectedPermit::new(rejected_permit),
                            invalid,
                            error,
                        });
                    }
                };
                if next_exhausted::<W, $next_slot>(&remaining) {
                    return Ok($transition::Stopped($stop($stop_input {
                        prefix,
                        remaining,
                        $($prior,)*
                        $field: accounted_report,
                        blocker: PhaseKind::$next_kind,
                    })));
                }
                Ok($transition::Advanced($next_stage {
                    prefix,
                    $($prior,)*
                    $field: accounted_report,
                    permit: PhaseWorkPermit::mint(remaining, binding),
                }))
            }

            pub(crate) fn fail(
                self,
                used: <W::$spec as PhaseSpec<$slot>>::Used,
                failure: <W::$spec as PhaseSpec<$slot>>::Failure,
            ) -> Result<
                LivePhaseStop<W, Prefix>,
                LiveAccountingRejection<'run, W, Prefix>,
            > {
                let Self { prefix, $($prior,)* permit } = self;
                let allowance = permit.allowance().clone();
                let report = PhaseWork::decode_failed(allowance, used, failure);
                let (remaining, _binding, accounted_report) = match charge(permit, report) {
                    Ok(parts) => parts,
                    Err(RawAccountingRejection { permit: rejected_permit, invalid, error }) => {
                        return Err(LiveAccountingRejection::$rejection {
                            prefix,
                            $($prior,)*
                            permit: RejectedPermit::new(rejected_permit),
                            invalid,
                            error,
                        });
                    }
                };
                Ok($stop($stop_input {
                    prefix,
                    remaining,
                    $($prior,)*
                    $field: accounted_report,
                    blocker: PhaseKind::$kind,
                }))
            }

            pub(crate) fn unavailable(
                self,
                cause: <W::$spec as PhaseSpec<$slot>>::Precondition,
            ) -> Result<
                LivePhaseStop<W, Prefix>,
                LiveAccountingRejection<'run, W, Prefix>,
            > {
                let Self { prefix, $($prior,)* permit } = self;
                let allowance = permit.allowance().clone();
                let report = PhaseWork::decode_unavailable(
                    allowance,
                    PhaseUnavailableCause::PreconditionFailed(cause),
                );
                let (remaining, _binding, accounted_report) = match charge(permit, report) {
                    Ok(parts) => parts,
                    Err(RawAccountingRejection { permit: rejected_permit, invalid, error }) => {
                        return Err(LiveAccountingRejection::$rejection {
                            prefix,
                            $($prior,)*
                            permit: RejectedPermit::new(rejected_permit),
                            invalid,
                            error,
                        });
                    }
                };
                Ok($stop($stop_input {
                    prefix,
                    remaining,
                    $($prior,)*
                    $field: accounted_report,
                    blocker: PhaseKind::$kind,
                }))
            }

        }
    };
}

stage_methods!(
    SelectionStage => SelectionTransition -> RealizationStage,
    current: SelectionSlot / Selection / selection / Selection,
    prior: [],
    next: RealizationSlot / Realization / stop_selection / StopSelection,
    rejection: Selection
);

impl<'run, W: WorkSpec, Prefix> RealizationStage<'run, W, Prefix> {
    pub(crate) fn pass(
        self,
        used: <W::Realization as PhaseSpec<RealizationSlot>>::Used,
    ) -> Result<LivePhaseStop<W, Prefix>, LiveAccountingRejection<'run, W, Prefix>> {
        let Self {
            prefix,
            selection,
            permit,
        } = self;
        let report = PhaseWork::decode_passed(permit.allowance().clone(), used);
        let (remaining, _binding, realization) = match charge(permit, report) {
            Ok(parts) => parts,
            Err(RawAccountingRejection {
                permit: rejected_permit,
                invalid,
                error,
            }) => {
                return Err(LiveAccountingRejection::Realization {
                    prefix,
                    selection,
                    permit: RejectedPermit::new(rejected_permit),
                    invalid,
                    error,
                });
            }
        };
        Ok(stop_realization(StopRealization {
            prefix,
            remaining,
            selection,
            realization,
            blocker: PhaseKind::Realization,
        }))
    }

    pub(crate) fn complete_then_protocol_rejected(
        self,
        used: <W::Realization as PhaseSpec<RealizationSlot>>::Used,
        cause: ProtocolRejection,
    ) -> Result<LivePhaseStop<W, Prefix>, LiveAccountingRejection<'run, W, Prefix>> {
        let Self {
            prefix,
            selection,
            permit,
        } = self;
        let report = PhaseWork::decode_completed(permit.allowance().clone(), used);
        let (remaining, _binding, realization) = match charge(permit, report) {
            Ok(parts) => parts,
            Err(RawAccountingRejection {
                permit: rejected_permit,
                invalid,
                error,
            }) => {
                return Err(LiveAccountingRejection::Realization {
                    prefix,
                    selection,
                    permit: RejectedPermit::new(rejected_permit),
                    invalid,
                    error,
                });
            }
        };
        Ok(protocol_after_realization(
            prefix,
            remaining,
            selection,
            realization,
            cause,
        ))
    }
}

impl<'run, W: WorkSpec, Prefix> MaterializationStage<'run, W, Prefix> {
    pub(crate) fn complete_then_protocol_rejected(
        self,
        used: <W::Materialization as PhaseSpec<MaterializationSlot>>::Used,
        cause: ProtocolRejection,
    ) -> Result<LivePhaseStop<W, Prefix>, LiveAccountingRejection<'run, W, Prefix>> {
        let Self {
            prefix,
            selection,
            realization,
            repair_construction,
            backend,
            permit,
        } = self;
        let report = PhaseWork::decode_completed(permit.allowance().clone(), used);
        let (remaining, _binding, materialization) = match charge(permit, report) {
            Ok(parts) => parts,
            Err(RawAccountingRejection {
                permit: rejected_permit,
                invalid,
                error,
            }) => {
                return Err(LiveAccountingRejection::Materialization {
                    prefix,
                    selection,
                    realization,
                    repair_construction,
                    backend,
                    permit: RejectedPermit::new(rejected_permit),
                    invalid,
                    error,
                });
            }
        };
        Ok(protocol_after_materialization(
            ProtocolAfterMaterialization {
                prefix,
                remaining,
                selection,
                realization,
                repair_construction,
                backend,
                materialization,
                cause,
            },
        ))
    }
}
stage_methods!(
    RealizationStage => RealizationTransition -> RepairConstructionStage,
    current: RealizationSlot / Realization / realization / Realization,
    prior: [selection],
    next: RepairConstructionSlot / RepairConstruction / stop_realization / StopRealization,
    rejection: Realization
);
stage_methods!(
    RepairConstructionStage => RepairConstructionTransition -> BackendStage,
    current: RepairConstructionSlot / RepairConstruction / repair_construction / RepairConstruction,
    prior: [selection, realization],
    next: BackendSlot / Backend / stop_repair_construction / StopRepairConstruction,
    rejection: RepairConstruction
);
stage_methods!(
    BackendStage => BackendTransition -> MaterializationStage,
    current: BackendSlot / Backend / backend / Backend,
    prior: [selection, realization, repair_construction],
    next: MaterializationSlot / Materialization / stop_backend / StopBackend,
    rejection: Backend
);
stage_methods!(
    MaterializationStage => MaterializationTransition -> EvaluationStage,
    current: MaterializationSlot / Materialization / materialization / Materialization,
    prior: [selection, realization, repair_construction, backend],
    next: EvaluationSlot / Evaluation / stop_materialization / StopMaterialization,
    rejection: Materialization
);
