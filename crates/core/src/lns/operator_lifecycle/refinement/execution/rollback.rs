// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Transactional rollback-boundary construction.
#![expect(
    clippy::expect_used,
    reason = "the caller supplies only proposal-refinement visits by construction"
)]

use super::{Branch, ProposalRefinementVisit};

pub(super) fn boundary(
    schedule_slot: u64,
    parent_index: usize,
    parents: &[Branch],
    visit: &ProposalRefinementVisit,
) -> crate::RefinementRollbackBoundary {
    crate::RefinementRollbackBoundary {
        schema_version: crate::REFINEMENT_ROLLBACK_BOUNDARY_SCHEMA_VERSION,
        schedule_slot,
        triggering_operator_visit: visit.id.clone(),
        triggering_parent: proposal_parent(visit).expect("refinement visit parent"),
        layer_inputs: parents.iter().map(branch_occurrence).collect(),
        processed_input_prefix: u64::try_from(parent_index + 1)
            .expect("validated proposal bounds fit canonical u64 identities"),
        first_uninvoked: parents.get(parent_index + 1).map(branch_occurrence),
    }
}

pub(super) fn transition(
    schedule_slot: u64,
    parents: &[Branch],
    visits: &[ProposalRefinementVisit],
    aliases: &[crate::ConvergentRefinementAlias],
    outputs: &[Branch],
    rollback: Option<crate::RefinementRollbackBoundary>,
) -> crate::RefinementLayerTransition {
    crate::RefinementLayerTransition {
        schema_version: crate::REFINEMENT_LAYER_TRANSITION_SCHEMA_VERSION,
        schedule_slot,
        input_frontier: parents.iter().map(branch_occurrence).collect(),
        visits: visits
            .iter()
            .map(|visit| crate::RefinementVisitTransition {
                operator_visit: visit.id.clone(),
                disposition: visit.disposition,
            })
            .collect(),
        aliases: aliases.to_vec(),
        output_frontier: outputs.iter().map(branch_occurrence).collect(),
        rollback,
    }
}

fn branch_occurrence(branch: &Branch) -> crate::PreRefinementCandidateOccurrence {
    crate::PreRefinementCandidateOccurrence {
        source_candidate_id: branch.root_candidate_id.clone(),
        source_pool_rank: branch.path.backend_pool_rank,
        source_assignment_fingerprint: branch.candidate.assignment_fingerprint.clone(),
        refinement_path: branch.path.steps.clone(),
    }
}

fn proposal_parent(
    visit: &ProposalRefinementVisit,
) -> Option<crate::PreRefinementCandidateOccurrence> {
    match &visit.parent {
        crate::OperatorVisitParent::ProposalRefinement { candidate, .. } => Some(candidate.clone()),
        crate::OperatorVisitParent::PreLns { .. }
        | crate::OperatorVisitParent::Neighborhood { .. } => None,
    }
}
