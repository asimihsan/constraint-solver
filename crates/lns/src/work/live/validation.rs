// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Engine-owned final validation transition for live phase work.

use super::super::PhaseSpec;
use super::super::ValidationSlot;
use super::rejection::RejectedPermit;
use super::stops::{StopValidation, stop_validation};
use super::{
    LiveAccountingRejection, PhaseWork, RawAccountingRejection, ValidationStage,
    ValidationTransition, WorkSpec, charge,
};

impl<'run, W: WorkSpec, Prefix> ValidationStage<'run, W, Prefix> {
    pub(crate) fn complete(
        self,
        used: <W::Validation as PhaseSpec<ValidationSlot>>::Used,
    ) -> Result<ValidationTransition<W, Prefix>, LiveAccountingRejection<'run, W, Prefix>> {
        let Self {
            prefix,
            selection,
            realization,
            repair_construction,
            backend,
            materialization,
            evaluation,
            permit,
        } = self;
        let report = PhaseWork::decode_completed(permit.allowance().clone(), used);
        let (remaining, _binding, accounted_report) = match charge(permit, report) {
            Ok(parts) => parts,
            Err(RawAccountingRejection {
                permit: rejected_permit,
                invalid,
                error,
            }) => {
                return Err(LiveAccountingRejection::Validation {
                    prefix,
                    selection,
                    realization,
                    repair_construction,
                    backend,
                    materialization,
                    evaluation,
                    permit: RejectedPermit::new(rejected_permit),
                    invalid,
                    error,
                });
            }
        };
        Ok(ValidationTransition::Completed(stop_validation(
            StopValidation {
                prefix,
                remaining,
                selection,
                realization,
                repair_construction,
                backend,
                materialization,
                evaluation,
                validation: accounted_report,
            },
        )))
    }

    pub(crate) fn fail(
        self,
        used: <W::Validation as PhaseSpec<ValidationSlot>>::Used,
        failure: <W::Validation as PhaseSpec<ValidationSlot>>::Failure,
    ) -> Result<super::LivePhaseStop<W, Prefix>, LiveAccountingRejection<'run, W, Prefix>> {
        let Self {
            prefix,
            selection,
            realization,
            repair_construction,
            backend,
            materialization,
            evaluation,
            permit,
        } = self;
        let report = PhaseWork::decode_failed(permit.allowance().clone(), used, failure);
        let (remaining, _binding, accounted_report) = match charge(permit, report) {
            Ok(parts) => parts,
            Err(RawAccountingRejection {
                permit: rejected_permit,
                invalid,
                error,
            }) => {
                return Err(LiveAccountingRejection::Validation {
                    prefix,
                    selection,
                    realization,
                    repair_construction,
                    backend,
                    materialization,
                    evaluation,
                    permit: RejectedPermit::new(rejected_permit),
                    invalid,
                    error,
                });
            }
        };
        Ok(stop_validation(StopValidation {
            prefix,
            remaining,
            selection,
            realization,
            repair_construction,
            backend,
            materialization,
            evaluation,
            validation: accounted_report,
        }))
    }
}
