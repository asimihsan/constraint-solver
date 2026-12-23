// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact identities and closed outcomes for generic search-operator visits.

use serde::{Deserialize, Serialize};

use super::{DecisionRecordOrdinal, DomainEvidenceRef, LnsStepDecisionIdentity};
use crate::{LnsOperatorAction, OperatorSelectionRecord, SearchStateVisitIdentity};

#[path = "operator_visit/validation.rs"]
mod validation;

pub(in crate::lns) use validation::validate_domain_evidence_refs;
pub use validation::{OperatorVisitSequence, OperatorVisitValidationError};

/// Schema version for [`OperatorVisitEvent`].
pub const OPERATOR_VISIT_EVENT_SCHEMA_VERSION: u32 = 4;

/// Generic role occupied by one operator invocation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SearchOperatorRole {
    /// Deterministic improvement before ordinary LNS state is initialized.
    PreLnsHeuristic,
    /// Neighborhood selection followed by bounded repair.
    NeighborhoodRepair,
    /// Caller-defined refinement of one scoped repair candidate.
    ProposalRefinement,
}

pub use constraint_solver_model::{
    OperatorSelectionVisitKind, OperatorSelectionVisitOccurrence, OperatorVisitId,
    OperatorVisitParentId, PreRefinementCandidateOccurrence, RefinementPathStep,
};

/// Full typed parent and exact searchable source for an operator visit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OperatorVisitParent {
    /// Run-root pre-LNS schedule entry.
    PreLns {
        /// Zero-based configured slot.
        schedule_slot: usize,
        /// Stable runtime/config identity.
        operator_id: String,
        /// Ordinal among enabled semantic visits, independent of disabled slots.
        semantic_ordinal: u64,
        /// Exact state on which the visit ran.
        source_visit: SearchStateVisitIdentity,
    },
    /// Selected or swept neighborhood operator action.
    Neighborhood {
        /// Owning LNS step.
        step: LnsStepDecisionIdentity,
        /// Exact portfolio occurrence.
        occurrence: OperatorSelectionVisitOccurrence,
        /// Full selector record at invocation.
        selection_record: Box<OperatorSelectionRecord>,
        /// Canonical configured action.
        action: Box<LnsOperatorAction>,
        /// Exact state on which the visit ran.
        source_visit: SearchStateVisitIdentity,
    },
    /// Configured refiner applied to one exact candidate occurrence.
    ProposalRefinement {
        /// Exact input occurrence.
        candidate: PreRefinementCandidateOccurrence,
        /// Zero-based configured slot.
        schedule_slot: u64,
        /// Stable runtime/config identity.
        operator_id: String,
        /// Exact state on which the visit ran.
        source_visit: SearchStateVisitIdentity,
    },
}

impl OperatorVisitParent {
    /// Projects the compact parent identity used by [`OperatorVisitId`].
    #[must_use]
    pub fn parent_id(&self) -> OperatorVisitParentId {
        match self {
            Self::PreLns {
                operator_id,
                semantic_ordinal,
                ..
            } => OperatorVisitParentId::PreLns {
                operator_id: operator_id.clone(),
                semantic_ordinal: *semantic_ordinal,
            },
            Self::Neighborhood {
                step, occurrence, ..
            } => OperatorVisitParentId::Neighborhood {
                step: step.clone(),
                occurrence: occurrence.clone(),
            },
            Self::ProposalRefinement {
                candidate,
                schedule_slot,
                ..
            } => OperatorVisitParentId::ProposalRefinement {
                candidate: candidate.clone(),
                schedule_slot: *schedule_slot,
            },
        }
    }

    /// Returns the exact searchable state on which the operator executed.
    #[must_use]
    pub const fn source_visit(&self) -> &SearchStateVisitIdentity {
        match self {
            Self::PreLns { source_visit, .. }
            | Self::Neighborhood { source_visit, .. }
            | Self::ProposalRefinement { source_visit, .. } => source_visit,
        }
    }

    pub(super) const fn role(&self) -> SearchOperatorRole {
        match self {
            Self::PreLns { .. } => SearchOperatorRole::PreLnsHeuristic,
            Self::Neighborhood { .. } => SearchOperatorRole::NeighborhoodRepair,
            Self::ProposalRefinement { .. } => SearchOperatorRole::ProposalRefinement,
        }
    }
}

/// Generic reason that an invoked operator was ineligible.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorVisitIneligibleReason {
    /// No valid assignment scope was available.
    ScopeUnavailable,
    /// Generic declared preconditions were false.
    PreconditionsUnsatisfied,
    /// The invoked selector returned no neighborhood.
    SelectorReturnedNoNeighborhood,
}

/// Generic reason an eligible visit produced no candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorVisitNoProposalReason {
    /// The operator returned an empty candidate batch.
    EmptyBatch,
    /// The invoked bounded problem was infeasible.
    Infeasible,
    /// Normalization removed every candidate.
    AllCandidatesFiltered,
    /// Refinement policy explicitly dropped the input.
    InputDropped,
}

/// Generic unsupported-capability code.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorVisitUnsupportedCode {
    /// The runtime does not support this role.
    Role,
    /// The runtime does not support the required scope.
    Scope,
    /// Required deterministic execution is unsupported.
    DeterministicExecution,
}

/// Generic deterministic-work exhaustion code.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorVisitWorkExhaustedCode {
    /// The configured draft-attempt allowance was exhausted.
    DraftAttempts,
    /// The configured candidate bound was exhausted.
    CandidateLimit,
    /// The generic search-work allowance was exhausted.
    SearchWork,
}

/// Generic operator failure code; application details belong in domain evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorVisitFailureCode {
    /// Output did not satisfy the public data contract.
    MalformedOutput,
    /// Output escaped its authoritative assignment scope.
    ScopeViolation,
    /// Output exceeded a checked configured bound.
    BoundExceeded,
    /// State validation failed around application or rollback.
    StateMismatch,
    /// The domain rejected otherwise well-formed work.
    DomainRejected,
    /// A backend stopped on its own timeout rather than a deterministic solver allowance.
    BackendTimeout,
    /// A solver-owned lifecycle invariant failed.
    InternalInvariant,
}

/// Closed generic terminal outcome for one invoked operator.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OperatorVisitOutcome {
    /// The invocation was not eligible.
    Ineligible {
        /// Closed generic ineligibility reason.
        reason: OperatorVisitIneligibleReason,
    },
    /// The invocation was eligible but realized no proposal.
    EligibleNoProposal {
        /// Closed generic no-proposal reason.
        reason: OperatorVisitNoProposalReason,
    },
    /// Normalized output was identical to its input.
    UnchangedNoOp,
    /// One or more final candidates were realized.
    CandidatesRealized {
        /// Exact nonzero number of final proposals.
        proposal_count: u64,
    },
    /// A required generic capability was unsupported.
    Unsupported {
        /// Closed unsupported-capability code.
        code: OperatorVisitUnsupportedCode,
    },
    /// A deterministic work allowance was exhausted.
    DeterministicWorkExhausted {
        /// Closed exhausted-work category.
        code: OperatorVisitWorkExhaustedCode,
    },
    /// Invocation failed under a closed generic category.
    Failed {
        /// Closed generic failure code.
        code: OperatorVisitFailureCode,
    },
}

/// Versioned canonical evidence for one exact operator invocation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OperatorVisitEvent {
    /// Gap-free canonical stream ordinal assigned by the append authority.
    pub record_ordinal: DecisionRecordOrdinal,
    /// Exact event schema implemented by this build.
    pub schema_version: u32,
    /// Parent-qualified visit identity.
    pub id: OperatorVisitId,
    /// Generic role occupied by the invocation.
    pub role: SearchOperatorRole,
    /// Full typed parent and source-state evidence.
    pub parent: OperatorVisitParent,
    /// Closed terminal outcome.
    pub outcome: OperatorVisitOutcome,
    /// Payload-free references to caller-owned evidence.
    pub domain_evidence: Vec<DomainEvidenceRef>,
    /// Solver-owned deterministic work evidence for a pre-LNS heuristic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_lns_work: Option<crate::OperatorWorkEvidence>,
    /// Solver-owned deterministic work evidence for proposal refinement only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refinement_work: Option<crate::OperatorWorkEvidence>,
}
