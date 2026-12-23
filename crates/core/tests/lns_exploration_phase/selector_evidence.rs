// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Honest exact transcripts for the exploration test selector.

use constraint_solver_core::{
    DecisionEvidenceBoundedSelector, LnsOptions, NeighborhoodSelector as _,
    OperatorSelectionAttemptResult, OperatorSelectionSweepResult, OperatorSelectionTranscriptError,
    ProposalRealizationBound, ProposalRealizationBoundError,
};

use super::{PhaseToy, SweepSelector, exact_single_selector};

impl DecisionEvidenceBoundedSelector<PhaseToy> for SweepSelector {
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<ProposalRealizationBound, ProposalRealizationBoundError> {
        Ok(ProposalRealizationBound {
            max_realized_proposals: 1_000,
            max_operator_visits: 1_000,
        })
    }

    fn exploration_sweep_with_decision_evidence(
        &mut self,
        problem: &PhaseToy,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Result<OperatorSelectionSweepResult, OperatorSelectionTranscriptError> {
        let ordinal = take_ordinal(self)?;
        let neighborhoods = self
            .exploration_sweep(problem, iteration, seed, rounds)
            .unwrap_or_default();
        Ok(exact_single_selector::sweep_result(
            neighborhoods,
            self.selector_id(),
            ordinal,
        ))
    }

    fn select_with_decision_evidence(
        &mut self,
        problem: &PhaseToy,
        iteration: u64,
        seed: u64,
    ) -> Result<OperatorSelectionAttemptResult, OperatorSelectionTranscriptError> {
        let ordinal = take_ordinal(self)?;
        let neighborhood = self.select(problem, iteration, seed);
        Ok(exact_single_selector::select_result(
            neighborhood,
            self.selector_id(),
            ordinal,
        ))
    }
}

fn take_ordinal(selector: &mut SweepSelector) -> Result<u64, OperatorSelectionTranscriptError> {
    let ordinal = selector.next_evidence_ordinal;
    selector.next_evidence_ordinal = ordinal
        .checked_add(1)
        .ok_or(OperatorSelectionTranscriptError::OccurrenceOverflow)?;
    Ok(ordinal)
}
