// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use crate::search::Problem;

use super::{ActionCapability, CandidateSubmission, ProposalTerminal};

/// Typed unavailable-action observation.
pub struct UnavailableAction<'menu, P: Problem> {
    pub(crate) action: ActionCapability<'menu, P>,
    pub(crate) cause: super::UnavailableCause,
}

/// The mutually exclusive result of one proposer call.
pub enum ProposalDecision<'menu, P: Problem> {
    /// A completed candidate state awaiting engine-owned evaluation and
    /// validation.
    Candidate {
        /// Evidence, relations, state, and the private evaluation stage.
        submission: Box<CandidateSubmission<'menu, P>>,
    },
    /// A stopped, rejected, or structurally invalid proposal progression.
    Terminal {
        /// Lossless terminal authority and every fact reached before it.
        terminal: Box<ProposalTerminal<'menu, P>>,
    },
}

/// Complete data-only result of one proposer call.
pub struct ProposalData<'menu, P: Problem> {
    pub(crate) unavailable: Vec<UnavailableAction<'menu, P>>,
    pub(crate) decision: ProposalDecision<'menu, P>,
    pub(crate) selected_operator: Option<crate::portfolio::SelectedOperatorEvidence>,
}

impl<'menu, P: Problem> ProposalData<'menu, P> {
    pub(super) fn candidate(
        submission: CandidateSubmission<'menu, P>,
        unavailable: Vec<UnavailableAction<'menu, P>>,
    ) -> Self {
        Self {
            unavailable,
            decision: ProposalDecision::Candidate {
                submission: Box::new(submission),
            },
            selected_operator: None,
        }
    }

    pub(super) fn terminal(
        terminal: ProposalTerminal<'menu, P>,
        unavailable: Vec<UnavailableAction<'menu, P>>,
    ) -> Self {
        Self {
            unavailable,
            decision: ProposalDecision::Terminal {
                terminal: Box::new(terminal),
            },
            selected_operator: None,
        }
    }

    pub(crate) fn with_selected_operator(
        mut self,
        selected_operator: crate::portfolio::SelectedOperatorEvidence,
    ) -> Self {
        self.selected_operator = Some(selected_operator);
        self
    }
}
