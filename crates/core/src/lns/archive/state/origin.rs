// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact proposal-origin projection for retained complete states.

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use crate::{LnsIterationReport, LnsProposalOriginToken};

pub(super) fn selected_proposal(report: &LnsIterationReport) -> Option<LnsProposalOriginToken> {
    crate::lns::report::returned_origin::selected_proposal_origin(report).cloned()
}
