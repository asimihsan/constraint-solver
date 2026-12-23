// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Honest exact transcripts for archive test selectors.

use constraint_solver_core::{
    DecisionEvidenceBoundedSelector, LnsOptions, NeighborhoodSelector as _,
    OperatorSelectionAttemptResult, OperatorSelectionTranscriptError, ProposalRealizationBound,
    ProposalRealizationBoundError,
};

use super::{ArchiveProblem, BasinSelector, ScriptedSelector, exact_single_selector};

macro_rules! exact_selector {
    ($selector:ty) => {
        impl DecisionEvidenceBoundedSelector<ArchiveProblem> for $selector {
            fn decision_evidence_proposal_bound(
                &self,
                _options: &LnsOptions,
            ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
                Ok(ProposalRealizationBound {
                    max_realized_proposals: 1_000,
                    max_operator_visits: 1_000,
                })
            }

            fn select_with_decision_evidence(
                &mut self,
                problem: &ArchiveProblem,
                iteration: u64,
                seed: u64,
            ) -> Result<OperatorSelectionAttemptResult, OperatorSelectionTranscriptError> {
                let neighborhood = self.select(problem, iteration, seed);
                Ok(exact_single_selector::select_result(
                    neighborhood,
                    self.selector_id(),
                    iteration,
                ))
            }
        }
    };
}

exact_selector!(BasinSelector);
exact_selector!(ScriptedSelector);
