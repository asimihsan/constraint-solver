// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Structural validation and exact realized-output consumption for refinement lineage.
#![expect(
    clippy::expect_used,
    clippy::missing_asserts_for_indexing,
    clippy::too_many_lines,
    clippy::type_complexity,
    reason = "closed lineage validation remains one auditable transaction over two-item windows and proven nonempty prefixes"
)]

use std::collections::{BTreeMap, BTreeSet};

use super::{
    LnsDecisionStreamError, OperatorVisitEvent, OperatorVisitParent,
    PROPOSAL_REFINEMENT_LINEAGE_SCHEMA_VERSION, ProposalRefinementLineageEvent, RefinementPathStep,
    RetainedRefinementLineage,
};

pub(super) fn validate_lineage(
    event: &ProposalRefinementLineageEvent,
    visits: &[OperatorVisitEvent],
) -> Result<
    (
        BTreeMap<crate::RepairCandidateId, RetainedRefinementLineage>,
        Vec<crate::OperatorVisitId>,
    ),
    LnsDecisionStreamError,
> {
    if event.schema_version != PROPOSAL_REFINEMENT_LINEAGE_SCHEMA_VERSION {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    }
    if event.root_input_count == 0 {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    }
    let mut nodes = BTreeMap::new();
    let visit_positions = visits
        .iter()
        .enumerate()
        .map(|(index, visit)| (visit.id.clone(), index))
        .collect::<BTreeMap<_, _>>();
    if event
        .nodes
        .iter()
        .map(|node| &node.path)
        .chain(event.retained.iter().map(|item| &item.path))
        .chain(
            event
                .aliases
                .iter()
                .flat_map(|alias| [&alias.discarded_path, &alias.retained_path]),
        )
        .chain(event.discarded_paths.iter())
        .any(|path| !rank_in_bounds(path.backend_pool_rank, event.root_input_count))
    {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    }
    let mut previous_node_key = None;
    for node in &event.nodes {
        if nodes.insert(node.path.clone(), node).is_some() {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        let Some(last) = node.path.steps.last() else {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        };
        let parent_steps = &node.path.steps[..node.path.steps.len() - 1];
        let matches = visits
            .iter()
            .filter(|visit| visit_matches(visit, node.path.backend_pool_rank, parent_steps, last))
            .collect::<Vec<_>>();
        if matches.len() != 1 || node.producing_operator_visit != matches[0].id {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        let key = (
            *visit_positions
                .get(&node.producing_operator_visit)
                .ok_or(LnsDecisionStreamError::InvalidRefinementLineage)?,
            last.child_ordinal,
        );
        if previous_node_key.is_some_and(|previous| previous >= key) {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        previous_node_key = Some(key);
    }
    let mut previous_unchanged = None;
    for output in &event.unchanged_outputs {
        let Some(&visit_position) = visit_positions.get(&output.producing_operator_visit) else {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        };
        let visit = &visits[visit_position];
        let OperatorVisitParent::ProposalRefinement { candidate, .. } = &visit.parent else {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        };
        let key = (visit_position, output.child_ordinal);
        if previous_unchanged.is_some_and(|previous| previous >= key)
            || output.parent_assignment_fingerprint != candidate.source_assignment_fingerprint
            || output.child_ordinal
                >= visit
                    .refinement_work
                    .as_ref()
                    .map_or(0, |work| work.draft_attempts.returned)
        {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        previous_unchanged = Some(key);
    }
    for visit in visits {
        let mut children = BTreeMap::new();
        for node in event
            .nodes
            .iter()
            .filter(|node| node.producing_operator_visit == visit.id)
        {
            let child = node
                .path
                .steps
                .last()
                .ok_or(LnsDecisionStreamError::InvalidRefinementLineage)?;
            if children
                .insert(child.child_ordinal, &node.domain_evidence)
                .is_some()
            {
                return Err(LnsDecisionStreamError::InvalidRefinementLineage);
            }
        }
        for output in event
            .unchanged_outputs
            .iter()
            .filter(|output| output.producing_operator_visit == visit.id)
        {
            if children
                .insert(output.child_ordinal, &output.domain_evidence)
                .is_some()
            {
                return Err(LnsDecisionStreamError::InvalidRefinementLineage);
            }
        }
        let expected = children
            .values()
            .flat_map(|evidence| evidence.iter().cloned())
            .collect::<Vec<_>>();
        if visit.domain_evidence != expected {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
    }
    super::refinement_rollback_validation::validate_layer_transitions(event, visits)?;
    let mut retained = BTreeMap::new();
    let mut retained_paths = BTreeMap::new();
    for item in &event.retained {
        if retained
            .insert(item.candidate_id.clone(), item.clone())
            .is_some()
            || retained_paths
                .insert(item.path.clone(), item.assignment_fingerprint.clone())
                .is_some()
        {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        if !item.path.steps.is_empty()
            && nodes.get(&item.path).is_none_or(|node| {
                node.assignment_fingerprint != item.assignment_fingerprint
                    || Some(&node.producing_operator_visit)
                        != item.producing_operator_visit.as_ref()
            })
        {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        if item.path.steps.is_empty()
            && item
                .producing_operator_visit
                .as_ref()
                .is_some_and(|id| visits.iter().any(|visit| &visit.id == id))
        {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        if let Some(last) = item.path.steps.last() {
            let parent_steps = &item.path.steps[..item.path.steps.len() - 1];
            let matches = visits
                .iter()
                .filter(|visit| {
                    visit_matches(visit, item.path.backend_pool_rank, parent_steps, last)
                })
                .collect::<Vec<_>>();
            if matches.len() != 1 || item.producing_operator_visit.as_ref() != Some(&matches[0].id)
            {
                return Err(LnsDecisionStreamError::InvalidRefinementLineage);
            }
            if nodes
                .get(&item.path)
                .is_some_and(|node| node.domain_evidence != item.domain_evidence)
            {
                return Err(LnsDecisionStreamError::InvalidRefinementLineage);
            }
        }
        if !event.retained.windows(2).all(|pair| {
            (&pair[0].path, &pair[0].assignment_fingerprint)
                < (&pair[1].path, &pair[1].assignment_fingerprint)
        }) {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
    }
    let mut discarded = BTreeSet::new();
    let mut previous = None;
    for alias in &event.aliases {
        if alias.schema_version != crate::CONVERGENT_REFINEMENT_ALIAS_SCHEMA_VERSION
            || previous.is_some_and(|prior| prior >= &alias.discarded_path)
            || alias.discarded_path == alias.retained_path
            || !discarded.insert(alias.discarded_path.clone())
            || retained_paths.contains_key(&alias.discarded_path)
            || nodes
                .get(&alias.discarded_path)
                .is_none_or(|node| node.assignment_fingerprint != alias.assignment_fingerprint)
            || nodes
                .get(&alias.retained_path)
                .is_none_or(|node| node.assignment_fingerprint != alias.assignment_fingerprint)
            || !retained_paths
                .keys()
                .any(|final_path| same_prefix(&alias.retained_path, final_path))
        {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        previous = Some(&alias.discarded_path);
    }
    let alias_targets = event
        .aliases
        .iter()
        .map(|alias| alias.retained_path.clone())
        .collect::<BTreeSet<_>>();
    if discarded.iter().any(|path| alias_targets.contains(path)) {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    }
    let discarded_outputs = event
        .discarded_paths
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    if discarded_outputs.len() != event.discarded_paths.len()
        || !event
            .discarded_paths
            .windows(2)
            .all(|pair| pair[0] < pair[1])
        || discarded_outputs
            .iter()
            .any(|path| !nodes.contains_key(path))
        || discarded_outputs
            .iter()
            .any(|path| discarded.contains(path))
        || discarded_outputs
            .iter()
            .any(|path| alias_targets.contains(path))
    {
        return Err(LnsDecisionStreamError::InvalidRefinementLineage);
    }
    let mut prefixes = BTreeSet::new();
    for path in nodes.keys() {
        let reachable = retained_paths
            .keys()
            .any(|final_path| same_prefix(path, final_path))
            || discarded
                .iter()
                .any(|discarded_path| same_prefix(path, discarded_path))
            || discarded_outputs.contains(path);
        if !reachable {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        prefixes.insert((path.backend_pool_rank, path.steps.clone()));
    }
    let mut consumed = Vec::new();
    for (pool_rank, steps) in prefixes {
        let last = steps.last().expect("prefixes are nonempty");
        let parent_steps = &steps[..steps.len() - 1];
        let matches = visits
            .iter()
            .filter(|visit| visit_matches(visit, pool_rank, parent_steps, last))
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(LnsDecisionStreamError::InvalidRefinementLineage);
        }
        consumed.push(matches[0].id.clone());
    }
    Ok((retained, consumed))
}

fn rank_in_bounds(rank: u64, root_input_count: u64) -> bool {
    rank < root_input_count
}

fn visit_matches(
    visit: &OperatorVisitEvent,
    pool_rank: u64,
    parent_steps: &[RefinementPathStep],
    child: &RefinementPathStep,
) -> bool {
    matches!(
        &visit.parent,
        OperatorVisitParent::ProposalRefinement { candidate, schedule_slot, .. }
            if candidate.source_pool_rank == pool_rank
                && candidate.refinement_path == parent_steps
                && *schedule_slot == child.schedule_slot
                && visit.id.parent_visit_ordinal == child.visit_ordinal
                && child.child_ordinal < visit
                    .refinement_work
                    .as_ref()
                    .map_or(0, |work| work.draft_attempts.returned)
    )
}

fn same_prefix(
    prefix: &crate::RefinementCandidatePath,
    path: &crate::RefinementCandidatePath,
) -> bool {
    prefix.backend_pool_rank == path.backend_pool_rank && path.steps.starts_with(&prefix.steps)
}
