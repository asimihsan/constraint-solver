// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Stable LNS proposal, visit, and returned-state identities.

mod domain_evidence;
mod operator_visit;
mod state_visit;

use serde::{Deserialize, Serialize};

use crate::{RepairAssignmentFingerprint, RepairCandidateId};

pub use domain_evidence::{
    DOMAIN_EVIDENCE_REF_SCHEMA_VERSION, DomainEvidenceDigest, DomainEvidenceDigestAlgorithm,
    DomainEvidenceDigestEncoding, DomainEvidenceRef, DomainEvidenceRefValidationError,
    LnsEvidenceKind, LnsEvidencePolicyConfig, ValidatedDomainEvidenceRef,
};
pub use operator_visit::{
    OperatorSelectionVisitKind, OperatorSelectionVisitOccurrence, OperatorVisitId,
    OperatorVisitParentId, PreRefinementCandidateOccurrence, RefinementPathStep,
};
pub use state_visit::{LnsDecisionRunId, SearchStateVisitId, SearchStateVisitIdentity};

/// Exploration phase entry point.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsExplorationPhaseKind {
    /// Startup exploration before steady-state operator selection.
    Startup,
    /// Exploration immediately after restoring a complete archive state.
    Restart,
}

/// Execution context for one step decision.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsDecisionExecutionContext {
    /// Ordinary live LNS iteration.
    Ordinary,
    /// Startup or restart exploration.
    Exploration(LnsExplorationPhaseKind),
}

/// Stable identity for a step decision before repair proposals exist.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct LnsStepDecisionIdentity {
    /// Caller-owned run identity.
    pub run_id: String,
    /// Live outer-loop iteration.
    pub outer_iteration: u64,
    /// Ordinary or typed exploration context.
    pub execution: LnsDecisionExecutionContext,
    /// Solver-owned occurrence ordinal for a repeated exploration phase kind.
    pub phase_instance_ordinal: Option<u64>,
    /// Phase-local probe/trajectory ordinal.
    pub trajectory_ordinal: Option<u64>,
    /// Zero-based applied-step decision inside the trajectory.
    pub step_decision_ordinal: u64,
}

/// Solver-owned origin retained through application and solution-management seams.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LnsProposalOriginToken {
    /// Outer iteration that committed the proposal.
    pub outer_iteration: u64,
    /// Ordinary or typed exploration execution.
    pub execution: LnsDecisionExecutionContext,
    /// Solver-assigned exploration phase occurrence.
    pub phase_instance_ordinal: Option<u64>,
    /// Phase-local trajectory occurrence.
    pub trajectory_ordinal: Option<u64>,
    /// Zero-based decision inside the trajectory.
    pub step_decision_ordinal: u64,
    /// Zero-based proposal occurrence inside the decision.
    pub proposal_ordinal: u64,
    /// Candidate ID within the repair batch.
    pub candidate_id: RepairCandidateId,
    /// Scoped assignment fingerprint.
    pub assignment_fingerprint: RepairAssignmentFingerprint,
    /// Deterministic repair-pool rank.
    pub repair_pool_rank: u64,
    /// Stable neighborhood candidate/scope identity.
    pub neighborhood_candidate_id: String,
    /// Exact operator visit that realized this proposal on evidence-aware runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producing_operator_visit: Option<OperatorVisitId>,
    /// Exact payload-free domain evidence retained through every application.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub domain_evidence: Vec<DomainEvidenceRef>,
}

/// Exact occurrence coordinates for one proposal within one `LnsReport`.
///
/// The containing report supplies the run boundary. These fixed-width fields
/// join one proposal decision inside that run without using a fingerprint,
/// score, candidate label, repair-pool rank, or serialized hash as identity.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LnsProposalOccurrenceIdentity {
    /// Outer LNS iteration that owns the proposal.
    pub outer_iteration: u64,
    /// Ordinary or typed exploration execution.
    pub execution: crate::LnsDecisionExecutionContext,
    /// Solver-assigned exploration phase occurrence.
    pub phase_instance_ordinal: Option<u64>,
    /// Phase-local trajectory occurrence.
    pub trajectory_ordinal: Option<u64>,
    /// Decision ordinal inside the ordinary iteration or trajectory.
    pub step_decision_ordinal: u64,
    /// Proposal ordinal inside the decision.
    pub proposal_ordinal: u64,
}

impl From<&LnsProposalOriginToken> for LnsProposalOccurrenceIdentity {
    fn from(origin: &LnsProposalOriginToken) -> Self {
        Self {
            outer_iteration: origin.outer_iteration,
            execution: origin.execution,
            phase_instance_ordinal: origin.phase_instance_ordinal,
            trajectory_ordinal: origin.trajectory_ordinal,
            step_decision_ordinal: origin.step_decision_ordinal,
            proposal_ordinal: origin.proposal_ordinal,
        }
    }
}

/// Producer-owned origin of the mutable state returned by an LNS run.
///
/// This names the state itself. `LnsFinalStateReport` separately says
/// whether terminal policy returned the latest accepted state or restored the
/// best-known snapshot.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "origin", rename_all = "kebab-case", deny_unknown_fields)]
pub enum LnsReturnedStateOrigin {
    /// The state present when the run started.
    RunStart,
    /// State established by one exact retained pre-LNS selection record.
    PreLnsSelection {
        /// Zero-based record ordinal in `LnsReport::pre_lns_selections`.
        record_ordinal: u64,
    },
    /// The originating state could not be certified after archive recovery.
    UnverifiedArchiveRecovery {
        /// Iteration owning the attempted restore and its recorded outcome.
        iteration: u64,
    },
    /// Terminal restoration failed and the compatibility path could not
    /// certify the recovered state's exact origin.
    UnverifiedTerminalRecovery,
    /// State established by one exact proposal occurrence in this run.
    Proposal {
        /// Fixed-width proposal occurrence coordinates.
        occurrence: LnsProposalOccurrenceIdentity,
    },
}

impl LnsReturnedStateOrigin {
    /// Identifies a returned state by the proposal that established it.
    #[must_use]
    pub fn proposal(origin: &LnsProposalOriginToken) -> Self {
        Self::Proposal {
            occurrence: LnsProposalOccurrenceIdentity::from(origin),
        }
    }
}
