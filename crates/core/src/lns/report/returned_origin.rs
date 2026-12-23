// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Returned-state origins and their producer-owned report lookup.

pub use constraint_solver_model::{LnsProposalOccurrenceIdentity, LnsReturnedStateOrigin};

pub(in crate::lns) fn selected_proposal_origin(
    report: &crate::LnsIterationReport,
) -> Option<&crate::LnsProposalOriginToken> {
    report
        .candidate_evaluations
        .iter()
        .find(|candidate| candidate.selected())
        .map(|candidate| &candidate.proposal_origin)
}
