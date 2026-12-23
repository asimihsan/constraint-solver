// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact live-frontier and transactional rollback validation.

use std::collections::BTreeMap;

use super::{
    LnsDecisionStreamError, OperatorVisitEvent, OperatorVisitOutcome, OperatorVisitParent,
    ProposalRefinementLineageEvent, RefinementPathStep, RefinementVisitDisposition,
};

pub(super) fn validate_layer_transitions(
    event: &ProposalRefinementLineageEvent,
    visits: &[OperatorVisitEvent],
) -> Result<(), LnsDecisionStreamError> {
    if event.layer_transitions.is_empty() {
        return invalid();
    }
    let mut previous_slot = None;
    let mut previous_output = None;
    let mut consumed_visits = Vec::new();
    for transition in &event.layer_transitions {
        if transition.schema_version != crate::REFINEMENT_LAYER_TRANSITION_SCHEMA_VERSION
            || previous_slot.is_some_and(|slot| slot >= transition.schedule_slot)
            || !canonical_frontier(&transition.input_frontier)
            || !canonical_frontier(&transition.output_frontier)
            || previous_output
                .as_ref()
                .is_some_and(|output| output != &transition.input_frontier)
        {
            return invalid();
        }
        previous_slot = Some(transition.schedule_slot);
        previous_output = Some(transition.output_frontier.clone());
        validate_transition(event, visits, transition)?;
        consumed_visits.extend(
            transition
                .visits
                .iter()
                .map(|record| record.operator_visit.clone()),
        );
    }
    let actual_visits = visits
        .iter()
        .map(|visit| visit.id.clone())
        .collect::<Vec<_>>();
    if consumed_visits != actual_visits {
        return invalid();
    }
    let projected_rollbacks = event
        .layer_transitions
        .iter()
        .filter_map(|transition| transition.rollback.clone())
        .collect::<Vec<_>>();
    if projected_rollbacks != event.rollback_boundaries {
        return invalid();
    }
    validate_root_frontier(event)?;
    validate_final_frontier(event)?;
    Ok(())
}

fn validate_transition(
    event: &ProposalRefinementLineageEvent,
    visits: &[OperatorVisitEvent],
    transition: &crate::RefinementLayerTransition,
) -> Result<(), LnsDecisionStreamError> {
    let layer_visits = visits
        .iter()
        .filter(|visit| {
            matches!(
                &visit.parent,
                OperatorVisitParent::ProposalRefinement { schedule_slot, .. }
                    if *schedule_slot == transition.schedule_slot
            )
        })
        .collect::<Vec<_>>();
    if layer_visits.len() != transition.visits.len()
        || !layer_visits
            .iter()
            .zip(&transition.visits)
            .zip(&transition.input_frontier)
            .all(|((visit, record), input)| {
                visit.id == record.operator_visit && proposal_occurrence(visit) == Some(input)
            })
    {
        return invalid();
    }
    let rollback = transition.rollback.as_ref();
    let expected_visits = rollback.map_or(transition.input_frontier.len(), |boundary| {
        usize::try_from(boundary.processed_input_prefix).unwrap_or(usize::MAX)
    });
    if transition.visits.len() != expected_visits
        || transition.visits.len() > transition.input_frontier.len()
    {
        return invalid();
    }
    let mut raw_outputs = Vec::new();
    for ((visit, record), input) in layer_visits
        .iter()
        .zip(&transition.visits)
        .zip(&transition.input_frontier)
    {
        raw_outputs.extend(visit_outputs(event, visit, input, record.disposition)?);
    }
    raw_outputs.sort_by(occurrence_cmp);
    if let Some(boundary) = rollback {
        validate_boundary(transition, boundary, &layer_visits)?;
        if transition.aliases.is_empty()
            && transition.output_frontier == transition.input_frontier
            && transition
                .visits
                .last()
                .is_some_and(|visit| visit.disposition == RefinementVisitDisposition::Rollback)
        {
            return Ok(());
        }
        return invalid();
    }
    if transition
        .visits
        .iter()
        .any(|visit| visit.disposition == RefinementVisitDisposition::Rollback)
    {
        return invalid();
    }
    let (deduplicated, aliases) = deduplicate(raw_outputs);
    if transition.output_frontier != deduplicated || transition.aliases != aliases {
        return invalid();
    }
    Ok(())
}

fn visit_outputs(
    event: &ProposalRefinementLineageEvent,
    visit: &OperatorVisitEvent,
    input: &crate::PreRefinementCandidateOccurrence,
    disposition: RefinementVisitDisposition,
) -> Result<Vec<crate::PreRefinementCandidateOccurrence>, LnsDecisionStreamError> {
    let nodes = event
        .nodes
        .iter()
        .filter(|node| node.producing_operator_visit == visit.id)
        .collect::<Vec<_>>();
    let unchanged = event
        .unchanged_outputs
        .iter()
        .filter(|output| output.producing_operator_visit == visit.id)
        .collect::<Vec<_>>();
    let output = match disposition {
        RefinementVisitDisposition::Changed
            if !nodes.is_empty()
                && matches!(
                    visit.outcome,
                    OperatorVisitOutcome::CandidatesRealized { proposal_count }
                        if usize::try_from(proposal_count).ok() == Some(nodes.len())
                ) =>
        {
            let mut outputs = nodes
                .into_iter()
                .map(|node| crate::PreRefinementCandidateOccurrence {
                    source_candidate_id: input.source_candidate_id.clone(),
                    source_pool_rank: node.path.backend_pool_rank,
                    source_assignment_fingerprint: node.assignment_fingerprint.clone(),
                    refinement_path: node.path.steps.clone(),
                })
                .collect::<Vec<_>>();
            if !unchanged.is_empty() {
                outputs.push(input.clone());
            }
            outputs
        }
        RefinementVisitDisposition::UnchangedNoOp
            if nodes.is_empty()
                && !unchanged.is_empty()
                && visit.outcome == OperatorVisitOutcome::UnchangedNoOp =>
        {
            vec![input.clone()]
        }
        RefinementVisitDisposition::PassThrough
            if nodes.is_empty() && unchanged.is_empty() && closed_error_outcome(&visit.outcome) =>
        {
            vec![input.clone()]
        }
        RefinementVisitDisposition::Drop
            if nodes.is_empty()
                && unchanged.is_empty()
                && (closed_error_outcome(&visit.outcome)
                    || visit.outcome
                        == (OperatorVisitOutcome::EligibleNoProposal {
                            reason: crate::OperatorVisitNoProposalReason::EmptyBatch,
                        })) =>
        {
            Vec::new()
        }
        RefinementVisitDisposition::Rollback
            if nodes.is_empty() && unchanged.is_empty() && closed_error_outcome(&visit.outcome) =>
        {
            Vec::new()
        }
        RefinementVisitDisposition::Changed
        | RefinementVisitDisposition::UnchangedNoOp
        | RefinementVisitDisposition::PassThrough
        | RefinementVisitDisposition::Drop
        | RefinementVisitDisposition::Rollback => return invalid(),
    };
    Ok(output)
}

fn validate_boundary(
    transition: &crate::RefinementLayerTransition,
    boundary: &crate::RefinementRollbackBoundary,
    visits: &[&OperatorVisitEvent],
) -> Result<(), LnsDecisionStreamError> {
    let processed = usize::try_from(boundary.processed_input_prefix)
        .map_err(|_error| LnsDecisionStreamError::InvalidRefinementLineage)?;
    let Some(trigger) = visits.last() else {
        return invalid();
    };
    if boundary.schema_version != crate::REFINEMENT_ROLLBACK_BOUNDARY_SCHEMA_VERSION
        || boundary.schedule_slot != transition.schedule_slot
        || boundary.layer_inputs != transition.input_frontier
        || processed != visits.len()
        || boundary.triggering_operator_visit != trigger.id
        || proposal_occurrence(trigger) != Some(&boundary.triggering_parent)
        || transition.input_frontier.get(processed - 1) != Some(&boundary.triggering_parent)
        || boundary.first_uninvoked != transition.input_frontier.get(processed).cloned()
    {
        return invalid();
    }
    Ok(())
}

fn validate_root_frontier(
    event: &ProposalRefinementLineageEvent,
) -> Result<(), LnsDecisionStreamError> {
    let roots = &event.layer_transitions[0].input_frontier;
    if u64::try_from(roots.len()).ok() != Some(event.root_input_count)
        || !roots.iter().enumerate().all(|(rank, root)| {
            u64::try_from(rank).is_ok_and(|portable_rank| root.source_pool_rank == portable_rank)
                && root.refinement_path.is_empty()
                && !root.source_candidate_id.as_str().trim().is_empty()
                && !root
                    .source_assignment_fingerprint
                    .as_str()
                    .trim()
                    .is_empty()
        })
    {
        return invalid();
    }
    Ok(())
}

fn validate_final_frontier(
    event: &ProposalRefinementLineageEvent,
) -> Result<(), LnsDecisionStreamError> {
    let Some(final_transition) = event.layer_transitions.last() else {
        return invalid();
    };
    let final_frontier = &final_transition.output_frontier;
    if final_frontier.len() != event.retained.len()
        || !final_frontier
            .iter()
            .zip(&event.retained)
            .all(|(frontier, retained)| {
                frontier.source_pool_rank == retained.path.backend_pool_rank
                    && frontier.refinement_path == retained.path.steps
                    && frontier.source_assignment_fingerprint == retained.assignment_fingerprint
                    && (!retained.path.steps.is_empty()
                        || frontier.source_candidate_id == retained.candidate_id)
            })
    {
        return invalid();
    }
    Ok(())
}

fn deduplicate(
    raw: Vec<crate::PreRefinementCandidateOccurrence>,
) -> (
    Vec<crate::PreRefinementCandidateOccurrence>,
    Vec<crate::ConvergentRefinementAlias>,
) {
    let mut retained = Vec::new();
    let mut fingerprints = BTreeMap::new();
    let mut aliases = Vec::new();
    for occurrence in raw {
        if let Some(&winner) = fingerprints.get(&occurrence.source_assignment_fingerprint) {
            aliases.push(crate::ConvergentRefinementAlias {
                schema_version: crate::CONVERGENT_REFINEMENT_ALIAS_SCHEMA_VERSION,
                discarded_path: occurrence_path(&occurrence),
                retained_path: occurrence_path(&retained[winner]),
                assignment_fingerprint: occurrence.source_assignment_fingerprint,
            });
        } else {
            fingerprints.insert(
                occurrence.source_assignment_fingerprint.clone(),
                retained.len(),
            );
            retained.push(occurrence);
        }
    }
    (retained, aliases)
}

fn occurrence_path(
    occurrence: &crate::PreRefinementCandidateOccurrence,
) -> crate::RefinementCandidatePath {
    crate::RefinementCandidatePath {
        backend_pool_rank: occurrence.source_pool_rank,
        steps: occurrence.refinement_path.clone(),
    }
}

fn canonical_frontier(frontier: &[crate::PreRefinementCandidateOccurrence]) -> bool {
    frontier.windows(2).all(|pair| match pair {
        [left, right] => occurrence_cmp(left, right).is_lt(),
        [] | [_] | [_, _, ..] => false,
    })
}

fn occurrence_cmp(
    left: &crate::PreRefinementCandidateOccurrence,
    right: &crate::PreRefinementCandidateOccurrence,
) -> std::cmp::Ordering {
    occurrence_key(left).cmp(&occurrence_key(right))
}

fn occurrence_key(
    occurrence: &crate::PreRefinementCandidateOccurrence,
) -> (
    u64,
    &[RefinementPathStep],
    &crate::RepairAssignmentFingerprint,
    &crate::RepairCandidateId,
) {
    (
        occurrence.source_pool_rank,
        &occurrence.refinement_path,
        &occurrence.source_assignment_fingerprint,
        &occurrence.source_candidate_id,
    )
}

const fn proposal_occurrence(
    visit: &OperatorVisitEvent,
) -> Option<&crate::PreRefinementCandidateOccurrence> {
    match &visit.parent {
        OperatorVisitParent::ProposalRefinement { candidate, .. } => Some(candidate),
        OperatorVisitParent::PreLns { .. } | OperatorVisitParent::Neighborhood { .. } => None,
    }
}

const fn closed_error_outcome(outcome: &OperatorVisitOutcome) -> bool {
    matches!(
        outcome,
        OperatorVisitOutcome::Unsupported { .. }
            | OperatorVisitOutcome::DeterministicWorkExhausted { .. }
            | OperatorVisitOutcome::Failed { .. }
    )
}

const fn invalid<T>() -> Result<T, LnsDecisionStreamError> {
    Err(LnsDecisionStreamError::InvalidRefinementLineage)
}
