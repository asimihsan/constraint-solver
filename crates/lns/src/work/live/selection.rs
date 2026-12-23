// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

use super::{
    LiveAccountingRejection, LivePhaseStop, PhaseKind, PhaseSpec, PhaseUnavailableCause, PhaseWork,
    ProtocolRejection, RawAccountingRejection, RejectedPermit, SelectionSlot, SelectionStage,
    StopSelection, WorkSpec, charge, stop_selection,
};

impl<'run, W: WorkSpec, Prefix> SelectionStage<'run, W, Prefix> {
    pub(crate) fn protocol_rejected(self, cause: ProtocolRejection) -> LivePhaseStop<W, Prefix> {
        let Self { prefix, permit } = self;
        let report = PhaseWork::decode_unavailable(
            permit.allowance().clone(),
            PhaseUnavailableCause::ProtocolRejected(cause),
        );
        let (remaining, _binding) = permit.into_parts();
        stop_selection(StopSelection {
            prefix,
            remaining,
            selection: report,
            blocker: PhaseKind::Selection,
        })
    }

    pub(crate) fn protocol_rejected_after_work(
        self,
        used: <W::Selection as PhaseSpec<SelectionSlot>>::Used,
        cause: ProtocolRejection,
    ) -> Result<LivePhaseStop<W, Prefix>, LiveAccountingRejection<'run, W, Prefix>> {
        self.unavailable_after_work(used, PhaseUnavailableCause::ProtocolRejected(cause))
    }

    pub(crate) fn unavailable_after_work(
        self,
        used: <W::Selection as PhaseSpec<SelectionSlot>>::Used,
        cause: PhaseUnavailableCause<<W::Selection as PhaseSpec<SelectionSlot>>::Precondition>,
    ) -> Result<LivePhaseStop<W, Prefix>, LiveAccountingRejection<'run, W, Prefix>> {
        let Self { prefix, permit } = self;
        let report =
            PhaseWork::decode_executed_unavailable(permit.allowance().clone(), used, cause);
        let (remaining, _binding, selection) = match charge(permit, report) {
            Ok(parts) => parts,
            Err(RawAccountingRejection {
                permit: rejected_permit,
                invalid,
                error,
            }) => {
                return Err(LiveAccountingRejection::Selection {
                    prefix,
                    permit: RejectedPermit::new(rejected_permit),
                    invalid,
                    error,
                });
            }
        };
        Ok(stop_selection(StopSelection {
            prefix,
            remaining,
            selection,
            blocker: PhaseKind::Selection,
        }))
    }
}
