// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Online exact proposal-origin assignment.
#![expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "sibling candidate modules share this internal transfer object"
)]

use crate::{LnsProposalOriginToken, repair::RepairCandidate};

use super::super::outcome::IterationContext;

#[derive(Clone)]
pub(super) struct CandidateOriginOverride {
    pub(super) producing_operator_visit: Option<crate::OperatorVisitId>,
    pub(super) domain_evidence: Vec<crate::DomainEvidenceRef>,
}

pub(super) fn proposal_origin(
    context: &IterationContext,
    proposal_ordinal: usize,
    candidate: &RepairCandidate,
    origin_override: Option<&CandidateOriginOverride>,
) -> Result<LnsProposalOriginToken, std::num::TryFromIntError> {
    Ok(LnsProposalOriginToken {
        outer_iteration: context.iteration,
        execution: context.execution,
        phase_instance_ordinal: context.phase_instance_ordinal,
        trajectory_ordinal: context.trajectory_ordinal,
        step_decision_ordinal: context.step_decision_ordinal,
        proposal_ordinal: u64::try_from(proposal_ordinal)?,
        candidate_id: candidate.id.clone(),
        assignment_fingerprint: candidate.assignment_fingerprint.clone(),
        repair_pool_rank: candidate.repair_pool_rank,
        neighborhood_candidate_id: context.neighborhood.name.clone(),
        producing_operator_visit: origin_override
            .and_then(|origin| origin.producing_operator_visit.clone())
            .or_else(|| context.producing_operator_visit.clone()),
        domain_evidence: origin_override.map_or_else(
            || {
                context
                    .pending_operator_visit
                    .as_ref()
                    .map_or_else(Vec::new, |visit| visit.domain_evidence.clone())
            },
            |origin| origin.domain_evidence.clone(),
        ),
    })
}
