// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Canonical decision-stream construction and validation.

#![expect(
    clippy::multiple_inherent_impl,
    reason = "detached validation is isolated from stream and lifecycle validation"
)]

#[path = "validation/references.rs"]
mod references;

use std::collections::{BTreeMap, BTreeSet};

use super::model::{
    LnsAppliedStepEvent, LnsArchiveDecisionEvent, LnsDecisionExecutionContext,
    LnsDecisionStreamError, LnsProposalDecisionEvent, LnsStepDecisionEvent,
};
use super::{LnsDecisionEvidenceContext, LnsDecisionStream, LnsProposalDecisionValidationError};

impl LnsDecisionStream {
    /// Validates detached decision families without constructing, sorting, or
    /// assigning lifecycle identity to a canonical stream.
    ///
    /// This compatibility validator exists for callers checking untrusted
    /// decision evidence records. Only the online evidence recorder can construct
    /// the authoritative evidence stream.
    #[expect(
        clippy::too_many_arguments,
        reason = "detached closed record families remain explicit"
    )]
    pub fn validate_decision_families(
        context: &LnsDecisionEvidenceContext,
        steps: Vec<LnsStepDecisionEvent>,
        proposals: Vec<LnsProposalDecisionEvent>,
        applied: Vec<LnsAppliedStepEvent>,
        promotions: Vec<super::LnsBestPromotionEvent>,
        commits: Vec<super::LnsTrajectoryCommitEvent>,
        archives: Vec<LnsArchiveDecisionEvent>,
    ) -> Result<(), LnsDecisionStreamError> {
        context.validate()?;
        let step_ids = unique_steps(&steps)?;
        let proposal_ids = unique_proposals(&proposals, &step_ids)?;
        super::proposal_objective_validation::validate_proposals(
            &context.objective_observation,
            &proposals,
            &[],
        )
        .map_err(|source| LnsDecisionStreamError::InvalidProposalObjectiveEvidence { source })?;
        validate_required_identities(context, &steps, &proposals)?;
        validate_applied_steps(&applied, &step_ids, &proposal_ids, &proposals)?;
        references::validate_commits(&commits, &step_ids, &applied)?;
        references::validate_promotions(
            &promotions,
            &proposal_ids,
            &proposals,
            &applied,
            &commits,
        )?;
        validate_archive_actions(&archives, &proposal_ids)?;
        validate_ordinals(&steps, &proposals)
    }
}

/// Validates the proposal, step, application, promotion, trajectory, and archive
/// joins of an already ordered online stream.
pub(super) fn validate_online_semantics(
    stream: &LnsDecisionStream,
) -> Result<(), LnsDecisionStreamError> {
    let steps = stream.step_decisions().cloned().collect::<Vec<_>>();
    let proposals = stream.proposal_decisions().cloned().collect::<Vec<_>>();
    let applied = stream.applied_steps().cloned().collect::<Vec<_>>();
    let promotions = stream.best_promotions().cloned().collect::<Vec<_>>();
    let commits = stream.trajectory_commits().cloned().collect::<Vec<_>>();
    let archives = stream.archive_actions().cloned().collect::<Vec<_>>();
    let context = LnsDecisionEvidenceContext {
        schema_version: super::LNS_DECISION_EVIDENCE_CONTEXT_SCHEMA_VERSION,
        run_id: stream.run_id.clone(),
        effective_config_id: stream.effective_config_id.clone(),
        objective_observation: stream.objective_observation.clone(),
    };
    let step_ids = unique_steps(&steps)?;
    let proposal_ids = unique_proposals(&proposals, &step_ids)?;
    let visits = stream.operator_visits().cloned().collect::<Vec<_>>();
    super::proposal_objective_validation::validate_proposals(
        &context.objective_observation,
        &proposals,
        &visits,
    )
    .map_err(|source| LnsDecisionStreamError::InvalidProposalObjectiveEvidence { source })?;
    validate_required_identities(&context, &steps, &proposals)?;
    validate_applied_steps(&applied, &step_ids, &proposal_ids, &proposals)?;
    references::validate_commits(&commits, &step_ids, &applied)?;
    references::validate_promotions(&promotions, &proposal_ids, &proposals, &applied, &commits)?;
    validate_archive_actions(&archives, &proposal_ids)?;
    validate_ordinals(&steps, &proposals)
}

fn unique_steps(
    events: &[LnsStepDecisionEvent],
) -> Result<BTreeSet<super::LnsStepDecisionIdentity>, LnsDecisionStreamError> {
    let mut identities = BTreeMap::new();
    for event in events {
        if let Some(existing) = identities.insert(event.identity.clone(), event) {
            return Err(if existing == event {
                LnsDecisionStreamError::DuplicateIdenticalStep
            } else {
                LnsDecisionStreamError::DuplicateConflictingStep
            });
        }
    }
    Ok(identities.into_keys().collect())
}

fn unique_proposals(
    events: &[LnsProposalDecisionEvent],
    steps: &BTreeSet<super::LnsStepDecisionIdentity>,
) -> Result<BTreeSet<super::LnsProposalDecisionIdentity>, LnsDecisionStreamError> {
    let mut identities = BTreeMap::new();
    for event in events {
        if !steps.contains(&event.identity.step) {
            return Err(LnsDecisionStreamError::DanglingProposalStep);
        }
        event.validate().map_err(proposal_validation_error)?;
        if let Some(existing) = identities.insert(event.identity.clone(), event) {
            return Err(if existing == event {
                LnsDecisionStreamError::DuplicateIdenticalProposal
            } else {
                LnsDecisionStreamError::DuplicateConflictingProposal
            });
        }
    }
    Ok(identities.into_keys().collect())
}

const fn proposal_validation_error(
    error: LnsProposalDecisionValidationError,
) -> LnsDecisionStreamError {
    match error {
        LnsProposalDecisionValidationError::MissingIdentity { .. } => {
            LnsDecisionStreamError::MissingIdentity
        }
        LnsProposalDecisionValidationError::DispositionFlagsMismatch => {
            LnsDecisionStreamError::InconsistentProposalDisposition
        }
        source @ (LnsProposalDecisionValidationError::ScoreSchemaMismatch { .. }
        | LnsProposalDecisionValidationError::InvalidOperatorAction(_)
        | LnsProposalDecisionValidationError::FeasibilityStatusMismatch
        | LnsProposalDecisionValidationError::Memory(_)
        | LnsProposalDecisionValidationError::Acceptance(_)
        | LnsProposalDecisionValidationError::InvalidObjectiveEvidence
        | LnsProposalDecisionValidationError::InvalidDispositionShape { .. }) => {
            LnsDecisionStreamError::InvalidProposalDecision { source }
        }
    }
}

fn validate_applied_steps(
    events: &[LnsAppliedStepEvent],
    steps: &BTreeSet<super::LnsStepDecisionIdentity>,
    proposals: &BTreeSet<super::LnsProposalDecisionIdentity>,
    proposal_events: &[LnsProposalDecisionEvent],
) -> Result<(), LnsDecisionStreamError> {
    let mut applied = BTreeSet::new();
    for event in events {
        if !steps.contains(&event.step) {
            return Err(LnsDecisionStreamError::DanglingAppliedStep);
        }
        if !applied.insert(event.step.clone()) {
            return Err(LnsDecisionStreamError::DuplicateAppliedStep);
        }
        if !proposals.contains(&event.selected_proposal) {
            return Err(LnsDecisionStreamError::DanglingAppliedProposal);
        }
        if event.selected_proposal.step != event.step
            || event
                .accepted_proposals
                .iter()
                .any(|identity| identity.step != event.step)
        {
            return Err(LnsDecisionStreamError::MismatchedOwningStep);
        }
        if event.accepted_proposals.windows(2).any(|pair| {
            let [left, right] = pair else {
                return false;
            };
            left >= right
        }) || event
            .accepted_proposals
            .iter()
            .any(|identity| !proposals.contains(identity))
            || !event.accepted_proposals.contains(&event.selected_proposal)
        {
            return Err(LnsDecisionStreamError::NoncanonicalAcceptedSet);
        }
        for identity in &event.accepted_proposals {
            let Some(proposal) = proposal_events
                .iter()
                .find(|proposal| proposal.identity == *identity)
            else {
                return Err(LnsDecisionStreamError::DanglingAppliedProposal);
            };
            if !proposal.disposition.accepted_set_member()
                || (identity == &event.selected_proposal && !proposal.disposition.selected())
                || (identity != &event.selected_proposal && proposal.disposition.selected())
            {
                return Err(LnsDecisionStreamError::InconsistentProposalDisposition);
            }
        }
        let complete_accepted = proposal_events
            .iter()
            .filter(|proposal| {
                proposal.identity.step == event.step && proposal.disposition.accepted_set_member()
            })
            .map(|proposal| proposal.identity.clone())
            .collect::<Vec<_>>();
        if event.accepted_proposals != complete_accepted {
            return Err(LnsDecisionStreamError::NoncanonicalAcceptedSet);
        }
    }
    Ok(())
}

fn validate_archive_actions(
    events: &[LnsArchiveDecisionEvent],
    proposals: &BTreeSet<super::LnsProposalDecisionIdentity>,
) -> Result<(), LnsDecisionStreamError> {
    let mut identities = BTreeSet::new();
    for event in events {
        let identity = (
            event.action.iteration,
            event.action.kind,
            event.action.fingerprint.as_ref(),
            event.action.source_accepted_iteration,
        );
        if !identities.insert(identity) {
            return Err(LnsDecisionStreamError::DuplicateArchiveAction);
        }
        let raw_entry = event.action.entry_originating_proposal.as_ref();
        let raw_cause = event.action.causing_proposal.as_ref();
        let projected_entry = event.entry_originating_proposal.as_ref();
        let projected_cause = event.causing_proposal.as_ref();
        if raw_entry
            != projected_entry
                .map(super::LnsProposalDecisionIdentity::origin_token)
                .as_ref()
            || raw_cause
                != projected_cause
                    .map(super::LnsProposalDecisionIdentity::origin_token)
                    .as_ref()
            || !archive_roles_are_valid(event.action.kind, raw_entry.is_some(), raw_cause.is_some())
            || (event.action.kind == crate::LnsArchiveEventKind::Inserted && raw_entry != raw_cause)
        {
            return Err(LnsDecisionStreamError::InvalidArchiveProvenance);
        }
    }
    if events
        .iter()
        .flat_map(|event| {
            [
                event.entry_originating_proposal.as_ref(),
                event.causing_proposal.as_ref(),
            ]
        })
        .flatten()
        .any(|identity| !proposals.contains(identity))
    {
        return Err(LnsDecisionStreamError::DanglingArchiveProposal);
    }
    Ok(())
}

const fn archive_roles_are_valid(
    kind: crate::LnsArchiveEventKind,
    has_entry: bool,
    has_cause: bool,
) -> bool {
    match kind {
        crate::LnsArchiveEventKind::Disabled => !has_entry && !has_cause,
        crate::LnsArchiveEventKind::Inserted
        | crate::LnsArchiveEventKind::DuplicateMerged
        | crate::LnsArchiveEventKind::Evicted => has_entry && has_cause,
        crate::LnsArchiveEventKind::RestartSelected
        | crate::LnsArchiveEventKind::RestoreCompleted => !has_cause,
    }
}

fn validate_required_identities(
    context: &LnsDecisionEvidenceContext,
    steps: &[LnsStepDecisionEvent],
    proposals: &[LnsProposalDecisionEvent],
) -> Result<(), LnsDecisionStreamError> {
    if steps
        .iter()
        .any(|event| event.identity.run_id.trim().is_empty())
        || proposals.iter().any(|event| {
            event.effective_config_id.trim().is_empty()
                || event.identity.neighborhood_candidate_id.trim().is_empty()
        })
    {
        return Err(LnsDecisionStreamError::MissingIdentity);
    }
    if steps
        .iter()
        .any(|event| event.identity.run_id != context.run_id)
        || proposals
            .iter()
            .any(|event| event.effective_config_id != context.effective_config_id)
    {
        return Err(LnsDecisionStreamError::ContextIdentityMismatch);
    }
    if steps.iter().any(|event| match event.identity.execution {
        LnsDecisionExecutionContext::Ordinary => {
            event.identity.phase_instance_ordinal.is_some()
                || event.identity.trajectory_ordinal.is_some()
                || event.identity.step_decision_ordinal != 0
        }
        LnsDecisionExecutionContext::Exploration(_) => {
            event.identity.phase_instance_ordinal.is_none()
                || (matches!(
                    event.outcome,
                    super::LnsStepDecisionOutcome::ProposalsEvaluated
                ) && event.identity.trajectory_ordinal.is_none())
        }
    }) {
        return Err(LnsDecisionStreamError::InvalidExecutionIdentity);
    }
    Ok(())
}

fn validate_ordinals(
    steps: &[LnsStepDecisionEvent],
    proposals: &[LnsProposalDecisionEvent],
) -> Result<(), LnsDecisionStreamError> {
    let phases = steps
        .iter()
        .filter_map(|event| event.identity.phase_instance_ordinal)
        .collect::<BTreeSet<_>>();
    if !dense_ordinals(phases.iter().copied()) {
        return Err(LnsDecisionStreamError::OutOfOrderPhaseOrdinal);
    }
    let mut trajectories = BTreeMap::<u64, BTreeSet<u64>>::new();
    for event in steps {
        if let (Some(phase), Some(trajectory)) = (
            event.identity.phase_instance_ordinal,
            event.identity.trajectory_ordinal,
        ) {
            trajectories.entry(phase).or_default().insert(trajectory);
        }
    }
    if trajectories
        .values()
        .any(|values| !dense_ordinals(values.iter().copied()))
    {
        return Err(LnsDecisionStreamError::OutOfOrderTrajectoryOrdinal);
    }
    let mut by_step = BTreeMap::<_, Vec<_>>::new();
    for event in proposals {
        by_step
            .entry(&event.identity.step)
            .or_default()
            .push(event.identity.proposal_ordinal);
    }
    if by_step
        .values()
        .any(|ordinals| !dense_ordinals(ordinals.iter().copied()))
    {
        return Err(LnsDecisionStreamError::OutOfOrderProposalOrdinal);
    }
    Ok(())
}

fn dense_ordinals(values: impl Iterator<Item = u64>) -> bool {
    values
        .enumerate()
        .all(|(index, value)| u64::try_from(index).ok() == Some(value))
}
