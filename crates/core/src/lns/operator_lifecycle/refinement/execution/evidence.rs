// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Buffered refinement results and visit evidence.

use crate::{DomainEvidenceRef, RepairCandidate};

use super::{ConvergentRefinementAlias, RefinementCandidatePath};

/// One final normalized candidate and caller-owned evidence references.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefinedProposalCandidate {
    /// Candidate with solver-owned final ID, rank, and fingerprint.
    pub candidate: RepairCandidate,
    /// Canonical full refinement ancestry.
    pub path: RefinementCandidatePath,
    /// Evidence references returned by the last changed refiner.
    pub domain_evidence: Vec<DomainEvidenceRef>,
    /// Last operator visit that changed this branch.
    pub producing_operator_visit: Option<crate::OperatorVisitId>,
}

/// Buffered authoritative result of all configured refinement layers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RefinedProposalCandidates {
    /// Final candidates in canonical path/fingerprint order.
    pub candidates: Vec<RefinedProposalCandidate>,
    /// Every globally deduplicated convergent ancestry.
    pub aliases: Vec<ConvergentRefinementAlias>,
    /// Transactionally published exact refinement visits.
    pub visits: Vec<ProposalRefinementVisit>,
    /// Every executed layer's exact live-frontier transition.
    pub layer_transitions: Vec<crate::RefinementLayerTransition>,
    /// Canonical projection of transition rollback markers.
    pub rollback_boundaries: Vec<crate::RefinementRollbackBoundary>,
}

/// One buffered proposal-refinement visit ready for online publication.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ProposalRefinementVisit {
    /// Exact run-qualified visit identity.
    pub id: crate::OperatorVisitId,
    /// Full parent including exact source searchable visit.
    pub parent: crate::OperatorVisitParent,
    /// Closed generic invocation outcome.
    pub outcome: crate::OperatorVisitOutcome,
    /// Exact solver-owned effect on the live layer frontier.
    pub disposition: crate::RefinementVisitDisposition,
    /// Exact canonical merge of changed and unchanged child references.
    pub domain_evidence: Vec<DomainEvidenceRef>,
    /// Every normalized changed output produced by this invocation.
    pub realized_outputs: Vec<crate::RefinementOutputNode>,
    /// Every validated unchanged draft in original child order.
    pub unchanged_outputs: Vec<crate::UnchangedRefinementOutput>,
    /// Exact deterministic work consumed by the invocation.
    pub work: super::super::OperatorWorkEvidence,
}
