// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Operator-visit and proposal transitions for lifecycle validation.

use super::super::{
    LnsDecisionStreamError, LnsProposalDecisionEvent, LnsProposalDisposition, OperatorVisitParent,
    VisitContinuityViolation,
};
use super::operator_authority::proposal_belongs_to_visit;
use super::state::LifecycleValidationState;
use super::support::RealizedOperatorVisit;

/// Validates one operator visit and records its typed proposal authority.
pub(super) fn validate_operator_visit(
    record: &super::super::OperatorVisitEvent,
    evidence_policy: &crate::LnsEvidencePolicyConfig,
    is_first_step: bool,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    state
        .operator_visits
        .observe(record, evidence_policy)
        .map_err(|source| LnsDecisionStreamError::InvalidOperatorVisit { source })?;
    let source_rule = match &record.parent {
        OperatorVisitParent::PreLns { source_visit, .. } => (is_first_step
            && source_visit == state.searchable.live())
        .then_some(())
        .ok_or(super::super::OperatorVisitSourceRule::PreLnsMustBeFirstAndLive),
        OperatorVisitParent::Neighborhood {
            step, source_visit, ..
        } => match state.operator_step_sources.get(step) {
            None => Err(super::super::OperatorVisitSourceRule::NeighborhoodStepNeverDecided),
            Some(recorded) if recorded == source_visit => Ok(()),
            Some(recorded) => Err(
                super::super::OperatorVisitSourceRule::NeighborhoodSourceDiffersFromStep {
                    step: Box::new(step.clone()),
                    recorded: recorded.clone(),
                    observed: source_visit.clone(),
                },
            ),
        },
        OperatorVisitParent::ProposalRefinement { source_visit, .. } => (state
            .active_step
            .is_some()
            && source_visit == state.searchable.currently_searched())
        .then_some(())
        .ok_or(super::super::OperatorVisitSourceRule::ProposalRefinementMustFollowActiveStep),
    };
    if let Err(rule) = source_rule {
        return Err(LnsDecisionStreamError::InvalidOperatorVisitSource { rule });
    }
    if let super::super::OperatorVisitOutcome::CandidatesRealized { proposal_count } =
        record.outcome
    {
        state.realized_operator_visits.insert(
            record.id.clone(),
            RealizedOperatorVisit::new(
                proposal_count,
                record.domain_evidence.clone(),
                record.parent.clone(),
            ),
        );
    }
    if matches!(
        record.parent,
        OperatorVisitParent::ProposalRefinement { .. }
    ) {
        state.refinement_visit_records.push(record.clone());
    }
    if matches!(record.parent, OperatorVisitParent::PreLns { .. }) {
        if !is_first_step || state.pending_pre_lns_visit.is_some() {
            return Err(LnsDecisionStreamError::InvalidPreLnsSelectionTransition);
        }
        state.pending_pre_lns_visit = Some(record.clone());
    }
    Ok(())
}

/// Validates and consumes one proposal against its producing visit.
pub(super) fn validate_proposal_decision(
    record: &LnsProposalDecisionEvent,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    validate_producing_visit(record, state)?;
    validate_proposal_order(record, state)
}

fn validate_producing_visit(
    record: &LnsProposalDecisionEvent,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    let Some(producing_visit) = record.identity.producing_operator_visit.as_ref() else {
        return Err(LnsDecisionStreamError::MissingProducingOperatorVisit);
    };
    let Some(realized_visit) = state.realized_operator_visits.get_mut(producing_visit) else {
        return Err(LnsDecisionStreamError::DanglingProducingOperatorVisit);
    };
    let refinement_passthrough = state
        .refinement_lineage
        .get(&record.identity.candidate_id)
        .is_some_and(|lineage| lineage.path.steps.is_empty());
    let owns_step = proposal_belongs_to_visit(
        realized_visit.parent(),
        &record.identity.step,
        record.operator_action.as_ref(),
    );
    let action_matches = realized_visit.action() == record.operator_action.as_ref();
    if !owns_step
        || !action_matches
        || (!matches!(
            realized_visit.parent(),
            OperatorVisitParent::ProposalRefinement { .. }
        ) && !refinement_passthrough
            && realized_visit.observed_count() >= realized_visit.expected_count())
    {
        return Err(LnsDecisionStreamError::MismatchedProducingOperatorVisit);
    }
    if !matches!(
        realized_visit.parent(),
        OperatorVisitParent::ProposalRefinement { .. }
    ) && realized_visit.domain_evidence() != record.identity.domain_evidence
    {
        return Err(LnsDecisionStreamError::MismatchedDomainEvidence);
    }
    match state
        .refinement_lineage
        .remove(&record.identity.candidate_id)
    {
        Some(lineage)
            if lineage.assignment_fingerprint != record.identity.assignment_fingerprint
                || lineage.producing_operator_visit.as_ref()
                    != record.identity.producing_operator_visit.as_ref()
                || lineage.domain_evidence != record.identity.domain_evidence =>
        {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        None if matches!(
            realized_visit.parent(),
            OperatorVisitParent::ProposalRefinement { .. }
        ) =>
        {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        Some(_) | None => {}
    }
    if !matches!(
        realized_visit.parent(),
        OperatorVisitParent::ProposalRefinement { .. }
    ) && !refinement_passthrough
    {
        realized_visit
            .increment_observed_count()
            .ok_or(LnsDecisionStreamError::IdentityIntegerOverflow)?;
    }
    Ok(())
}

fn validate_proposal_order(
    record: &LnsProposalDecisionEvent,
    state: &mut LifecycleValidationState,
) -> Result<(), LnsDecisionStreamError> {
    if state.active_step.as_ref() != Some(&record.identity.step) {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::StepDiffersFromActiveStep {
                observed: Box::new(record.identity.step.clone()),
                active: state.active_step.clone().map(Box::new),
            },
        ));
    }
    if record.identity.proposal_ordinal != state.next_proposal_ordinal {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::ProposalOrdinalDiffers {
                observed: record.identity.proposal_ordinal,
                expected: state.next_proposal_ordinal,
            },
        ));
    }
    let expected_source = state
        .searchable
        .for_execution(record.identity.step.execution);
    if record.source_visit != *expected_source {
        return Err(LnsDecisionStreamError::continuity(
            VisitContinuityViolation::SourceVisitDiffers {
                observed: record.source_visit.clone(),
                expected: expected_source.clone(),
            },
        ));
    }
    let rollback = state.rollbacks.remove(&record.identity);
    if (record.disposition == LnsProposalDisposition::Stale) != rollback.is_none() {
        return Err(LnsDecisionStreamError::InvalidTrialRollback);
    }
    let expected_rollback = state.pending_rollback.take();
    let rollback_valid = match record.disposition {
        LnsProposalDisposition::Stale => expected_rollback.is_none(),
        LnsProposalDisposition::EvaluationRefused
        | LnsProposalDisposition::MemoryVetoed
        | LnsProposalDisposition::AcceptanceRejected
        | LnsProposalDisposition::AcceptedUnselected
        | LnsProposalDisposition::SelectedApplied => {
            expected_rollback.as_ref() == Some(&record.identity)
        }
    };
    if !rollback_valid {
        return Err(LnsDecisionStreamError::InvalidTrialRollback);
    }
    state.next_proposal_ordinal = state
        .next_proposal_ordinal
        .checked_add(1)
        .ok_or(LnsDecisionStreamError::IdentityIntegerOverflow)?;
    state
        .proposal_sources
        .insert(record.identity.clone(), record.source_visit.clone());
    Ok(())
}
