// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact committed exploration path and proposal-origin projection.

use super::LnsDecisionStreamError;
use crate::lns::{LnsExplorationPhaseReport, LnsExplorationProbeReport, LnsStepDecisionIdentity};
use crate::{LnsDecisionEvidenceContext, LnsProposalDecisionIdentity};

pub(super) fn recorded_committed_steps(
    selected: &LnsExplorationProbeReport,
    context: &LnsDecisionEvidenceContext,
) -> Result<Vec<LnsStepDecisionIdentity>, LnsDecisionStreamError> {
    selected
        .steps
        .iter()
        .map(|step| {
            let mut selected_candidates = step
                .candidate_evaluations
                .iter()
                .filter(|candidate| candidate.selected());
            let Some(candidate) = selected_candidates.next() else {
                return Err(LnsDecisionStreamError::MissingCommittedStepOrigin);
            };
            if selected_candidates.next().is_some() {
                return Err(LnsDecisionStreamError::MissingCommittedStepOrigin);
            }
            Ok(LnsProposalDecisionIdentity::from_origin(
                context.run_id.clone(),
                &candidate.proposal_origin,
            )
            .step)
        })
        .collect()
}

pub(super) fn recorded_best_origin(
    phase: &LnsExplorationPhaseReport,
    context: &LnsDecisionEvidenceContext,
) -> Result<Option<LnsProposalDecisionIdentity>, LnsDecisionStreamError> {
    let Some(selected) = phase
        .selected_probe_index
        .and_then(|index| phase.probes.get(index))
    else {
        return Err(LnsDecisionStreamError::MissingPromotionOrigin);
    };
    Ok(selected.steps.iter().rev().find_map(|step| {
        step.best_promotion_origin
            .as_ref()
            .map(|origin| LnsProposalDecisionIdentity::from_origin(context.run_id.clone(), origin))
    }))
}
