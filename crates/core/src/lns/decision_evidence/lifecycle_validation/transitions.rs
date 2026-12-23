// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Ordinary proposal, trajectory, and step transitions.

use super::super::{
    LnsAppliedStepEvent, LnsDecisionStreamError, LnsStepDecisionEvent, LnsTrajectoryCommitEvent,
    ProposalRefinementLineageEvent, SearchStateAuthority, TrajectoryInstallationTransition,
    VisitContinuityViolation,
};
use super::state::LifecycleValidationState;
use super::support::mint;

pub(super) fn validate_refinement(
    record: &ProposalRefinementLineageEvent,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    if state.refinement_lineage_seen {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    }
    let (retained, consumed) = super::super::refinement_lineage_validation::validate_lineage(
        record,
        &state.refinement_visit_records,
    )?;
    let Some(root_visit) = state
        .realized_operator_visits
        .get_mut(&record.root_producing_operator_visit)
    else {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    };
    if !matches!(
        root_visit.parent(),
        super::super::OperatorVisitParent::Neighborhood { .. }
    ) || record.root_input_count != root_visit.expected_count()
        || root_visit.observed_count() != 0
    {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    }
    root_visit.set_observed_count(record.root_input_count);
    for visit in consumed {
        let Some(realized_visit) = state.realized_operator_visits.get_mut(&visit) else {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        };
        if !matches!(
            realized_visit.parent(),
            super::super::OperatorVisitParent::ProposalRefinement { .. }
        ) || realized_visit.observed_count() >= realized_visit.expected_count()
        {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        let observed = realized_visit
            .observed_count()
            .checked_add(1)
            .ok_or(LnsDecisionStreamError::IdentityIntegerOverflow)?;
        realized_visit.set_observed_count(observed);
    }
    state.refinement_lineage = retained;
    state.refinement_lineage_seen = true;
    state.refinement_visit_records.clear();
    Ok(())
}

pub(super) fn validate_rollback(
    record: &super::super::TrialRollbackTransition,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    if state.active_step.as_ref() != Some(&record.proposal.step)
        || record.proposal.proposal_ordinal != state.next_proposal_ordinal
        || state.pending_rollback.is_some()
        || record.source_visit
            != *state
                .searchable
                .for_execution(record.proposal.step.execution)
        || state
            .rollbacks
            .insert(record.proposal.clone(), record.source_visit.clone())
            .is_some()
    {
        return Err(LnsDecisionStreamError::InvalidTrialRollback);
    }
    state.pending_rollback = Some(record.proposal.clone());
    Ok(())
}

pub(super) fn validate_applied(
    record: &LnsAppliedStepEvent,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    let authority = record.disposition.authority();
    if state.active_step.as_ref() != Some(&record.step) {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::StepDiffersFromActiveStep {
                observed: Box::new(record.step.clone()),
                active: state.active_step.clone().map(Box::new),
            },
        ));
    }
    let expected_before = state.searchable.for_authority(authority);
    if record.before_visit != *expected_before {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::SourceVisitDiffers {
                observed: record.before_visit.clone(),
                expected: expected_before.clone(),
            },
        ));
    }
    let recorded_source = state.proposal_sources.get(&record.selected_proposal);
    if recorded_source != Some(&record.before_visit) {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::ApplicationSourceDiffersFromProposal {
                proposal: Box::new(record.selected_proposal.clone()),
                before: record.before_visit.clone(),
                recorded: recorded_source.cloned(),
            },
        ));
    }
    if !state.applied.insert(record.selected_proposal.clone()) {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::ProposalAppliedTwice {
                proposal: Box::new(record.selected_proposal.clone()),
            },
        ));
    }
    mint(&mut state.last_minted, &record.result_visit)?;
    state
        .searchable
        .apply_authority(authority, record.result_visit.clone());
    if authority == SearchStateAuthority::LiveCurrent {
        state.live_selection = super::state::LiveSelection::CommittedProposal;
    }
    state.proposal_results.insert(
        record.selected_proposal.clone(),
        record.result_visit.clone(),
    );
    if authority == SearchStateAuthority::TrajectoryLocal {
        state.trajectory_visits.insert(record.result_visit.clone());
    }
    Ok(())
}

pub(super) fn validate_trajectory_commit(
    record: &LnsTrajectoryCommitEvent,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    if !state
        .trajectory_visits
        .contains(&record.trajectory_terminal_source_visit)
    {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::TrajectoryNeverOpened {
                visit: record.trajectory_terminal_source_visit.clone(),
            },
        ));
    }
    state.committed_trajectory_last_step = record.speculative_steps.last().cloned();
    Ok(())
}

pub(super) fn validate_trajectory_installation(
    record: &TrajectoryInstallationTransition,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    if !state
        .trajectory_visits
        .remove(&record.trajectory_terminal_source_visit)
    {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::TrajectoryNeverOpened {
                visit: record.trajectory_terminal_source_visit.clone(),
            },
        ));
    }
    if record.before_live_visit != *state.searchable.live() {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::SourceVisitDiffers {
                observed: record.before_live_visit.clone(),
                expected: state.searchable.live().clone(),
            },
        ));
    }
    mint(&mut state.last_minted, &record.result_visit)?;
    state
        .searchable
        .close_trajectory(Some(record.result_visit.clone()));
    state.live_selection = super::state::LiveSelection::CommittedProposal;
    state
        .active_step
        .clone_from(&state.committed_trajectory_last_step);
    state.committed_trajectory_last_step = None;
    Ok(())
}

pub(super) fn validate_promotion(
    record: &super::super::LnsBestPromotionEvent,
    state: &LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    if state.active_step.as_ref() != Some(&record.step) {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::StepDiffersFromActiveStep {
                observed: Box::new(record.step.clone()),
                active: state.active_step.clone().map(Box::new),
            },
        ));
    }
    if record.causing_visit != *state.searchable.live() {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::PromotionCauseDiffersFromLive {
                observed: record.causing_visit.clone(),
                live: state.searchable.live().clone(),
            },
        ));
    }
    Ok(())
}

pub(super) fn validate_step(
    record: &LnsStepDecisionEvent,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    if state.pending_rollback.is_some() || !state.seen_steps.insert(record.identity.clone()) {
        return Err(LnsDecisionStreamError::InvalidTrialRollback);
    }
    state.active_step = Some(record.identity.clone());
    state.operator_step_sources.insert(
        record.identity.clone(),
        state
            .searchable
            .for_execution(record.identity.execution)
            .clone(),
    );
    state.next_proposal_ordinal = 0;
    state.refinement_lineage.clear();
    state.refinement_lineage_seen = false;
    Ok(())
}
