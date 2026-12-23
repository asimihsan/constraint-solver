// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Cross-event application, promotion, and trajectory references.

use std::collections::BTreeSet;

use super::super::{
    LnsAppliedStepDisposition, LnsAppliedStepEvent, LnsBestPromotionEvent,
    LnsDecisionExecutionContext, LnsDecisionStreamError, LnsProposalDecisionEvent,
    LnsProposalDecisionIdentity, LnsProposalDisposition, LnsStepDecisionIdentity,
    LnsTrajectoryCommitEvent,
};

pub(super) fn validate_promotions(
    events: &[LnsBestPromotionEvent],
    proposals: &BTreeSet<LnsProposalDecisionIdentity>,
    proposal_events: &[LnsProposalDecisionEvent],
    applied_events: &[LnsAppliedStepEvent],
    commits: &[LnsTrajectoryCommitEvent],
) -> Result<(), LnsDecisionStreamError> {
    let mut steps = BTreeSet::new();
    for event in events {
        if !steps.insert(event.step.clone()) {
            return Err(LnsDecisionStreamError::DuplicateBestPromotion);
        }
        if !proposals.contains(&event.causing_proposal) {
            return Err(LnsDecisionStreamError::DanglingPromotionProposal);
        }
        if event.causing_proposal.step != event.step {
            return Err(LnsDecisionStreamError::MismatchedOwningStep);
        }
        if !proposal_events.iter().any(|proposal| {
            proposal.identity == event.causing_proposal
                && proposal.disposition == LnsProposalDisposition::SelectedApplied
        }) {
            return Err(LnsDecisionStreamError::InconsistentProposalDisposition);
        }
        let Some(applied) = applied_events.iter().find(|applied| {
            let owns_step = applied.step == event.step;
            let selected_cause = applied.selected_proposal == event.causing_proposal;
            owns_step && selected_cause
        }) else {
            return Err(LnsDecisionStreamError::DanglingAppliedProposal);
        };
        if applied.disposition == LnsAppliedStepDisposition::SpeculativeTrajectory
            && !commits
                .iter()
                .any(|commit| commit.speculative_steps.contains(&event.step))
        {
            return Err(LnsDecisionStreamError::NoncanonicalTrajectoryCommit);
        }
    }
    Ok(())
}

pub(super) fn validate_commits(
    events: &[LnsTrajectoryCommitEvent],
    steps: &BTreeSet<LnsStepDecisionIdentity>,
    applied_events: &[LnsAppliedStepEvent],
) -> Result<(), LnsDecisionStreamError> {
    let mut phases = BTreeSet::new();
    for event in events {
        if !phases.insert(event.phase_instance_ordinal) {
            return Err(LnsDecisionStreamError::DuplicateTrajectoryCommit);
        }
        if event
            .speculative_steps
            .iter()
            .any(|identity| !steps.contains(identity))
        {
            return Err(LnsDecisionStreamError::DanglingTrajectoryStep);
        }
        let Some(first) = event.speculative_steps.first() else {
            return Err(LnsDecisionStreamError::NoncanonicalTrajectoryCommit);
        };
        if first.phase_instance_ordinal != Some(event.phase_instance_ordinal)
            || !matches!(first.execution, LnsDecisionExecutionContext::Exploration(_))
            || first.step_decision_ordinal != 0
            || event.speculative_steps.windows(2).any(|pair| {
                let [left, right] = pair else {
                    return true;
                };
                left.phase_instance_ordinal != right.phase_instance_ordinal
                    || left.execution != right.execution
                    || left.step_decision_ordinal.checked_add(1)
                        != Some(right.step_decision_ordinal)
            })
        {
            return Err(LnsDecisionStreamError::NoncanonicalTrajectoryCommit);
        }
        if event.speculative_steps.iter().any(|step| {
            applied_events
                .iter()
                .filter(|applied| {
                    applied.step == *step
                        && applied.disposition == LnsAppliedStepDisposition::SpeculativeTrajectory
                })
                .count()
                != 1
        }) {
            return Err(LnsDecisionStreamError::NoncanonicalTrajectoryCommit);
        }
    }
    Ok(())
}
