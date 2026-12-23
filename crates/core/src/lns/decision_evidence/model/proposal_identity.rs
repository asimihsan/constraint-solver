// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact proposal identity and its pre-application origin token.

use serde::{Deserialize, Serialize};

use super::{LnsProposalOriginToken, LnsStepDecisionIdentity};
use crate::{DomainEvidenceRef, OperatorVisitId, RepairAssignmentFingerprint, RepairCandidateId};

/// Stable identity for one concrete repaired proposal.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LnsProposalDecisionIdentity {
    /// Owning step decision.
    pub step: LnsStepDecisionIdentity,
    /// Zero-based proposal ordinal in evaluation order.
    pub proposal_ordinal: u64,
    /// Backend-supplied deterministic repair-pool rank.
    pub repair_pool_rank: u64,
    /// Backend-neutral candidate identity.
    pub candidate_id: RepairCandidateId,
    /// Fingerprint of the scoped assignment.
    pub assignment_fingerprint: RepairAssignmentFingerprint,
    /// Stable neighborhood candidate/scope identity.
    pub neighborhood_candidate_id: String,
    /// Exact operator visit that realized this proposal on evidence-aware runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producing_operator_visit: Option<OperatorVisitId>,
    /// Exact payload-free domain evidence retained by the producing visit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domain_evidence: Vec<DomainEvidenceRef>,
}

impl LnsProposalDecisionIdentity {
    /// Projects the solver-owned correlation token carried by solution management.
    pub fn origin_token(&self) -> LnsProposalOriginToken {
        LnsProposalOriginToken {
            outer_iteration: self.step.outer_iteration,
            execution: self.step.execution,
            phase_instance_ordinal: self.step.phase_instance_ordinal,
            trajectory_ordinal: self.step.trajectory_ordinal,
            step_decision_ordinal: self.step.step_decision_ordinal,
            proposal_ordinal: self.proposal_ordinal,
            candidate_id: self.candidate_id.clone(),
            assignment_fingerprint: self.assignment_fingerprint.clone(),
            repair_pool_rank: self.repair_pool_rank,
            neighborhood_candidate_id: self.neighborhood_candidate_id.clone(),
            producing_operator_visit: self.producing_operator_visit.clone(),
            domain_evidence: self.domain_evidence.clone(),
        }
    }

    /// Attaches caller-owned run identity to an exact solver-owned origin.
    pub fn from_origin(run_id: impl Into<String>, origin: &LnsProposalOriginToken) -> Self {
        Self {
            step: LnsStepDecisionIdentity {
                run_id: run_id.into(),
                outer_iteration: origin.outer_iteration,
                execution: origin.execution,
                phase_instance_ordinal: origin.phase_instance_ordinal,
                trajectory_ordinal: origin.trajectory_ordinal,
                step_decision_ordinal: origin.step_decision_ordinal,
            },
            proposal_ordinal: origin.proposal_ordinal,
            repair_pool_rank: origin.repair_pool_rank,
            candidate_id: origin.candidate_id.clone(),
            assignment_fingerprint: origin.assignment_fingerprint.clone(),
            neighborhood_candidate_id: origin.neighborhood_candidate_id.clone(),
            producing_operator_visit: origin.producing_operator_visit.clone(),
            domain_evidence: origin.domain_evidence.clone(),
        }
    }
}
