// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::super::ledger::{
    BackendWork, EvaluationWork, MaterializationWork, PhaseWorkComponents, PhaseWorkRemaining,
    PhaseWorkVector, RealizationWork, RepairWork, SelectionWork, ValidationWork,
};
use super::super::{
    BackendSlot, EvaluationSlot, MaterializationSlot, PhaseKind, PhaseSlot, PhaseSpec,
    PhaseUnavailableCause, PhaseWork, ProtocolRejection, RealizationSlot, RepairConstructionSlot,
    ValidationSlot, WorkSpec,
};
use super::LivePhaseStop;

fn unavailable<P, S>(
    allowance: &<P as PhaseSpec<S>>::Allowance,
    cause: PhaseUnavailableCause<P::Precondition>,
) -> PhaseWork<P, S>
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    PhaseWork::decode_unavailable(allowance.clone(), cause)
}

fn blocked<P, S>(allowance: &P::Allowance, blocker: PhaseKind) -> PhaseWork<P, S>
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    unavailable::<P, S>(allowance, PhaseUnavailableCause::BlockedBy(blocker))
}

pub(super) fn exhausted<P, S>(allowance: &P::Allowance) -> PhaseWork<P, S>
where
    S: PhaseSlot,
    P: PhaseSpec<S>,
{
    unavailable::<P, S>(allowance, PhaseUnavailableCause::AllowanceExhausted)
}

macro_rules! stop_builder {
    (
        $name:ident / $input:ident,
        current: $current:ident,
        args: [$($arg:ident : $arg_ty:ty),+ $(,)?],
        next: $next:ident : $next_ty:ty => $next_spec:ident / $next_slot:ty,
        suffix: [$($tail:ident : $tail_ty:ty => $tail_spec:ident / $tail_slot:ty),* $(,)?]
    ) => {
        pub(super) struct $input<W: WorkSpec, Prefix> {
            pub prefix: Prefix,
            pub remaining: PhaseWorkRemaining<W>,
            $(pub $arg: $arg_ty,)+
            pub blocker: PhaseKind,
        }

        pub(super) fn $name<W: WorkSpec, Prefix>(
            input: $input<W, Prefix>,
        ) -> LivePhaseStop<W, Prefix> {
            let $input {
                prefix,
                remaining,
                $($arg,)+
                blocker,
            } = input;
            let $next = if blocker == PhaseKind::$current {
                blocked::<W::$next_spec, $next_slot>(remaining.$next(), blocker)
            } else {
                exhausted::<W::$next_spec, $next_slot>(remaining.$next())
            };
            $(let $tail = blocked::<W::$tail_spec, $tail_slot>(remaining.$tail(), blocker);)*
            let receipt = PhaseWorkVector::from_live_components(PhaseWorkComponents {
                $($arg,)+
                $next,
                $($tail,)*
            });
            LivePhaseStop { prefix, receipt, remaining }
        }
    };
}

stop_builder!(
    stop_selection / StopSelection,
    current: Selection,
    args: [selection: SelectionWork<W>],
    next: realization: RealizationWork<W> => Realization / RealizationSlot,
    suffix: [
        repair_construction: RepairWork<W> => RepairConstruction / RepairConstructionSlot,
        backend: BackendWork<W> => Backend / BackendSlot,
        materialization: MaterializationWork<W> => Materialization / MaterializationSlot,
        evaluation: EvaluationWork<W> => Evaluation / EvaluationSlot,
        validation: ValidationWork<W> => Validation / ValidationSlot,
    ]
);
stop_builder!(
    stop_realization / StopRealization,
    current: Realization,
    args: [selection: SelectionWork<W>, realization: RealizationWork<W>],
    next: repair_construction: RepairWork<W> => RepairConstruction / RepairConstructionSlot,
    suffix: [
        backend: BackendWork<W> => Backend / BackendSlot,
        materialization: MaterializationWork<W> => Materialization / MaterializationSlot,
        evaluation: EvaluationWork<W> => Evaluation / EvaluationSlot,
        validation: ValidationWork<W> => Validation / ValidationSlot,
    ]
);
stop_builder!(
    stop_repair_construction / StopRepairConstruction,
    current: RepairConstruction,
    args: [selection: SelectionWork<W>, realization: RealizationWork<W>, repair_construction: RepairWork<W>],
    next: backend: BackendWork<W> => Backend / BackendSlot,
    suffix: [
        materialization: MaterializationWork<W> => Materialization / MaterializationSlot,
        evaluation: EvaluationWork<W> => Evaluation / EvaluationSlot,
        validation: ValidationWork<W> => Validation / ValidationSlot,
    ]
);
stop_builder!(
    stop_backend / StopBackend,
    current: Backend,
    args: [selection: SelectionWork<W>, realization: RealizationWork<W>, repair_construction: RepairWork<W>, backend: BackendWork<W>],
    next: materialization: MaterializationWork<W> => Materialization / MaterializationSlot,
    suffix: [evaluation: EvaluationWork<W> => Evaluation / EvaluationSlot, validation: ValidationWork<W> => Validation / ValidationSlot]
);
stop_builder!(
    stop_materialization / StopMaterialization,
    current: Materialization,
    args: [selection: SelectionWork<W>, realization: RealizationWork<W>, repair_construction: RepairWork<W>, backend: BackendWork<W>, materialization: MaterializationWork<W>],
    next: evaluation: EvaluationWork<W> => Evaluation / EvaluationSlot,
    suffix: [validation: ValidationWork<W> => Validation / ValidationSlot]
);
stop_builder!(
    stop_evaluation / StopEvaluation,
    current: Evaluation,
    args: [selection: SelectionWork<W>, realization: RealizationWork<W>, repair_construction: RepairWork<W>, backend: BackendWork<W>, materialization: MaterializationWork<W>, evaluation: EvaluationWork<W>],
    next: validation: ValidationWork<W> => Validation / ValidationSlot,
    suffix: []
);

pub(super) struct StopValidation<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub remaining: PhaseWorkRemaining<W>,
    pub selection: SelectionWork<W>,
    pub realization: RealizationWork<W>,
    pub repair_construction: RepairWork<W>,
    pub backend: BackendWork<W>,
    pub materialization: MaterializationWork<W>,
    pub evaluation: EvaluationWork<W>,
    pub validation: ValidationWork<W>,
}

pub(super) fn stop_validation<W: WorkSpec, Prefix>(
    input: StopValidation<W, Prefix>,
) -> LivePhaseStop<W, Prefix> {
    let StopValidation {
        prefix,
        remaining,
        selection,
        realization,
        repair_construction,
        backend,
        materialization,
        evaluation,
        validation,
    } = input;
    let receipt = PhaseWorkVector::from_live_components(PhaseWorkComponents {
        selection,
        realization,
        repair_construction,
        backend,
        materialization,
        evaluation,
        validation,
    });
    LivePhaseStop {
        prefix,
        receipt,
        remaining,
    }
}

pub(super) fn protocol_after_realization<W: WorkSpec, Prefix>(
    prefix: Prefix,
    remaining: PhaseWorkRemaining<W>,
    selection: SelectionWork<W>,
    realization: RealizationWork<W>,
    cause: ProtocolRejection,
) -> LivePhaseStop<W, Prefix> {
    let repair_construction = unavailable::<W::RepairConstruction, RepairConstructionSlot>(
        remaining.repair_construction(),
        PhaseUnavailableCause::ProtocolRejected(cause),
    );
    let receipt = PhaseWorkVector::from_live_components(PhaseWorkComponents {
        selection,
        realization,
        repair_construction,
        backend: blocked::<W::Backend, BackendSlot>(
            remaining.backend(),
            PhaseKind::RepairConstruction,
        ),
        materialization: blocked::<W::Materialization, MaterializationSlot>(
            remaining.materialization(),
            PhaseKind::RepairConstruction,
        ),
        evaluation: blocked::<W::Evaluation, EvaluationSlot>(
            remaining.evaluation(),
            PhaseKind::RepairConstruction,
        ),
        validation: blocked::<W::Validation, ValidationSlot>(
            remaining.validation(),
            PhaseKind::RepairConstruction,
        ),
    });
    LivePhaseStop {
        prefix,
        receipt,
        remaining,
    }
}

pub(super) struct ProtocolAfterMaterialization<W: WorkSpec, Prefix> {
    pub prefix: Prefix,
    pub remaining: PhaseWorkRemaining<W>,
    pub selection: SelectionWork<W>,
    pub realization: RealizationWork<W>,
    pub repair_construction: RepairWork<W>,
    pub backend: BackendWork<W>,
    pub materialization: MaterializationWork<W>,
    pub cause: ProtocolRejection,
}

pub(super) fn protocol_after_materialization<W: WorkSpec, Prefix>(
    input: ProtocolAfterMaterialization<W, Prefix>,
) -> LivePhaseStop<W, Prefix> {
    let ProtocolAfterMaterialization {
        prefix,
        remaining,
        selection,
        realization,
        repair_construction,
        backend,
        materialization,
        cause,
    } = input;
    let evaluation = unavailable::<W::Evaluation, EvaluationSlot>(
        remaining.evaluation(),
        PhaseUnavailableCause::ProtocolRejected(cause),
    );
    let receipt = PhaseWorkVector::from_live_components(PhaseWorkComponents {
        selection,
        realization,
        repair_construction,
        backend,
        materialization,
        evaluation,
        validation: blocked::<W::Validation, ValidationSlot>(
            remaining.validation(),
            PhaseKind::Evaluation,
        ),
    });
    LivePhaseStop {
        prefix,
        receipt,
        remaining,
    }
}
