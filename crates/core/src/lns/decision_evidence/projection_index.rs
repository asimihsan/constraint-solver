// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Reusable exact-origin indexes and checked projection ordinals.

use super::{LnsDecisionStreamError, LnsProposalDecisionEvent};

#[derive(Clone, Copy)]
pub(super) enum IndexedProposal {
    Unique(usize),
    Duplicate,
}

pub(super) type ProposalOriginIndex =
    std::collections::BTreeMap<crate::LnsProposalOriginToken, IndexedProposal>;

pub(super) fn proposal_origin_index(proposals: &[LnsProposalDecisionEvent]) -> ProposalOriginIndex {
    let mut index = ProposalOriginIndex::new();
    for (proposal_index, proposal) in proposals.iter().enumerate() {
        index
            .entry(proposal.identity.origin_token())
            .and_modify(|entry| *entry = IndexedProposal::Duplicate)
            .or_insert(IndexedProposal::Unique(proposal_index));
    }
    index
}

pub(super) fn checked_ordinal(value: usize) -> Result<u64, LnsDecisionStreamError> {
    u64::try_from(value).map_err(|_error| LnsDecisionStreamError::IdentityIntegerOverflow)
}

pub(super) fn validate_recorded_promotion(
    best_improved: bool,
    recorded: Option<&crate::LnsProposalOriginToken>,
    selected: Option<&super::LnsProposalDecisionIdentity>,
) -> Result<(), LnsDecisionStreamError> {
    if best_improved && recorded.is_none() {
        return Err(LnsDecisionStreamError::MissingPromotionOrigin);
    }
    if let Some(origin) = recorded
        && selected
            .map(super::LnsProposalDecisionIdentity::origin_token)
            .as_ref()
            != Some(origin)
    {
        return Err(LnsDecisionStreamError::MismatchedPromotionOrigin);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LnsDecisionExecutionContext, RepairAssignmentFingerprint, RepairCandidateId};

    #[test]
    fn speculative_best_mutation_requires_selected_exact_origin() {
        let selected = identity("candidate:selected");
        let mismatch = identity("candidate:other").origin_token();
        assert_eq!(
            validate_recorded_promotion(true, None, Some(&selected)),
            Err(LnsDecisionStreamError::MissingPromotionOrigin)
        );
        assert_eq!(
            validate_recorded_promotion(true, Some(&mismatch), Some(&selected)),
            Err(LnsDecisionStreamError::MismatchedPromotionOrigin)
        );
        assert_eq!(
            validate_recorded_promotion(true, Some(&selected.origin_token()), None),
            Err(LnsDecisionStreamError::MismatchedPromotionOrigin)
        );
        assert_eq!(
            validate_recorded_promotion(false, Some(&mismatch), None),
            Err(LnsDecisionStreamError::MismatchedPromotionOrigin)
        );
    }

    fn identity(candidate: &str) -> super::super::LnsProposalDecisionIdentity {
        super::super::LnsProposalDecisionIdentity {
            step: super::super::LnsStepDecisionIdentity {
                run_id: "run:test".to_owned(),
                outer_iteration: 0,
                execution: LnsDecisionExecutionContext::Exploration(
                    crate::LnsExplorationPhaseKind::Startup,
                ),
                phase_instance_ordinal: Some(0),
                trajectory_ordinal: Some(0),
                step_decision_ordinal: 0,
            },
            proposal_ordinal: 0,
            repair_pool_rank: 0,
            candidate_id: RepairCandidateId::from(candidate.to_owned()),
            assignment_fingerprint: RepairAssignmentFingerprint::from("assignment"),
            neighborhood_candidate_id: "operator".to_owned(),
        }
    }
}
