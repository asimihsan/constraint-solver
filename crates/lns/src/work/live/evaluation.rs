// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine-owned evaluation transitions.

use super::super::{
    EvaluationSlot, PhaseKind, PhaseSpec, PhaseUnavailableCause, ProtocolRejection, ValidationSlot,
};
use super::rejection::RejectedPermit;
use super::{
    EvaluationStage, EvaluationTransition, LiveAccountingRejection, LivePhaseStop, PhaseWork,
    PhaseWorkPermit, RawAccountingRejection, StopEvaluation, ValidationStage, WorkSpec, charge,
    next_exhausted, stop_evaluation,
};

impl<'run, W: WorkSpec, Prefix> EvaluationStage<'run, W, Prefix> {
    pub(crate) fn complete(
        self,
        used: <W::Evaluation as PhaseSpec<EvaluationSlot>>::Used,
    ) -> Result<EvaluationTransition<'run, W, Prefix>, LiveAccountingRejection<'run, W, Prefix>>
    {
        let Self {
            prefix,
            selection,
            realization,
            repair_construction,
            backend,
            materialization,
            permit,
        } = self;
        let report = PhaseWork::decode_completed(permit.allowance().clone(), used);
        let (remaining, binding, evaluation) = match charge(permit, report) {
            Ok(parts) => parts,
            Err(RawAccountingRejection {
                permit: rejected_permit,
                invalid,
                error,
            }) => {
                return Err(LiveAccountingRejection::Evaluation {
                    prefix,
                    selection,
                    realization,
                    repair_construction,
                    backend,
                    materialization,
                    permit: RejectedPermit::new(rejected_permit),
                    invalid,
                    error,
                });
            }
        };
        if next_exhausted::<W, ValidationSlot>(&remaining) {
            return Ok(EvaluationTransition::Stopped(stop_evaluation(
                StopEvaluation {
                    prefix,
                    remaining,
                    selection,
                    realization,
                    repair_construction,
                    backend,
                    materialization,
                    evaluation,
                    blocker: PhaseKind::Validation,
                },
            )));
        }
        Ok(EvaluationTransition::Advanced(ValidationStage {
            prefix,
            selection,
            realization,
            repair_construction,
            backend,
            materialization,
            evaluation,
            permit: PhaseWorkPermit::mint(remaining, binding),
        }))
    }

    pub(crate) fn protocol_rejected(self, cause: ProtocolRejection) -> LivePhaseStop<W, Prefix> {
        let Self {
            prefix,
            selection,
            realization,
            repair_construction,
            backend,
            materialization,
            permit,
        } = self;
        let report = PhaseWork::decode_unavailable(
            permit.allowance().clone(),
            PhaseUnavailableCause::ProtocolRejected(cause),
        );
        let (remaining, _binding) = permit.into_parts();
        stop_evaluation(StopEvaluation {
            prefix,
            remaining,
            selection,
            realization,
            repair_construction,
            backend,
            materialization,
            evaluation: report,
            blocker: PhaseKind::Evaluation,
        })
    }
}
