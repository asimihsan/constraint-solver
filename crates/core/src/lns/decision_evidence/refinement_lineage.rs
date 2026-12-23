// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Versioned final refinement paths and convergence authority.

use serde::{Deserialize, Serialize};

/// Schema implemented by [`ProposalRefinementLineageEvent`].
pub const PROPOSAL_REFINEMENT_LINEAGE_SCHEMA_VERSION: u32 = 5;
/// Schema implemented by embedded [`RefinementLayerTransition`] records.
pub const REFINEMENT_LAYER_TRANSITION_SCHEMA_VERSION: u32 = 1;
/// Schema implemented by embedded [`RefinementRollbackBoundary`] records.
pub const REFINEMENT_ROLLBACK_BOUNDARY_SCHEMA_VERSION: u32 = 2;
/// Schema implemented by embedded [`crate::ConvergentRefinementAlias`] records.
pub const CONVERGENT_REFINEMENT_ALIAS_SCHEMA_VERSION: u32 = 1;

/// Solver-owned effect of one refinement visit on its live layer frontier.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RefinementVisitDisposition {
    /// At least one normalized changed child entered the raw layer output.
    Changed,
    /// Only validated unchanged drafts retained the input once.
    UnchangedNoOp,
    /// Closed outcome policy retained the input without a returned draft.
    PassThrough,
    /// Closed outcome policy or an empty successful batch removed the input.
    Drop,
    /// Closed outcome policy rolled the whole layer back.
    Rollback,
}

/// One visit and its exact solver-owned frontier effect.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RefinementVisitTransition {
    /// Exact published visit.
    pub operator_visit: crate::OperatorVisitId,
    /// Effect applied while constructing the raw layer output.
    pub disposition: RefinementVisitDisposition,
}

/// Complete live-frontier transition for one configured refinement layer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RefinementLayerTransition {
    /// Embedded transition schema version.
    pub schema_version: u32,
    /// Configured layer slot.
    pub schedule_slot: u64,
    /// Complete canonical frontier before this layer executed.
    pub input_frontier: Vec<crate::PreRefinementCandidateOccurrence>,
    /// Invoked prefix and each visit's exact frontier effect.
    pub visits: Vec<RefinementVisitTransition>,
    /// Convergence aliases applied by this layer after raw output sorting.
    pub aliases: Vec<crate::ConvergentRefinementAlias>,
    /// Complete canonical committed frontier after rollback or deduplication.
    pub output_frontier: Vec<crate::PreRefinementCandidateOccurrence>,
    /// Transactional rollback marker, present exactly when this layer rolled back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback: Option<RefinementRollbackBoundary>,
}

/// One normalized changed output produced by an exact refinement visit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RefinementOutputNode {
    /// Canonical full changed path.
    pub path: crate::RefinementCandidatePath,
    /// Normalized scoped-assignment fingerprint at this exact node.
    pub assignment_fingerprint: crate::RepairAssignmentFingerprint,
    /// Exact visit that produced the node.
    pub producing_operator_visit: crate::OperatorVisitId,
    /// Child-specific validated caller evidence.
    pub domain_evidence: Vec<crate::DomainEvidenceRef>,
}

/// One validated no-op draft returned by an exact refinement visit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnchangedRefinementOutput {
    /// Exact visit that returned the draft.
    pub producing_operator_visit: crate::OperatorVisitId,
    /// Original zero-based position in the returned draft batch.
    pub child_ordinal: u64,
    /// Fingerprint of the unchanged parent assignment.
    pub parent_assignment_fingerprint: crate::RepairAssignmentFingerprint,
    /// Child-specific validated caller evidence retained for diagnostics.
    pub domain_evidence: Vec<crate::DomainEvidenceRef>,
}

/// One retained final candidate and its canonical changed ancestry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RetainedRefinementLineage {
    /// Solver-owned final candidate identity.
    pub candidate_id: crate::RepairCandidateId,
    /// Final normalized assignment fingerprint.
    pub assignment_fingerprint: crate::RepairAssignmentFingerprint,
    /// Canonical full changed path.
    pub path: crate::RefinementCandidatePath,
    /// Last visit that changed the candidate, absent for pass-through roots.
    pub producing_operator_visit: Option<crate::OperatorVisitId>,
    /// Final candidate-specific validated caller evidence.
    pub domain_evidence: Vec<crate::DomainEvidenceRef>,
}

/// Exact transactional boundary for one rolled-back refinement layer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RefinementRollbackBoundary {
    /// Embedded boundary schema version.
    pub schema_version: u32,
    /// Configured layer slot that rolled back.
    pub schedule_slot: u64,
    /// Visit whose outcome triggered the rollback.
    pub triggering_operator_visit: crate::OperatorVisitId,
    /// Exact parent occurrence processed by the triggering visit.
    pub triggering_parent: crate::PreRefinementCandidateOccurrence,
    /// Complete canonical layer input list captured before invocation.
    pub layer_inputs: Vec<crate::PreRefinementCandidateOccurrence>,
    /// Number of layer inputs invoked, including the trigger.
    pub processed_input_prefix: u64,
    /// First canonical layer input not invoked after rollback, if any.
    pub first_uninvoked: Option<crate::PreRefinementCandidateOccurrence>,
}

/// Authoritative lineage batch emitted after refinement visits and before proposals.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProposalRefinementLineageEvent {
    /// Gap-free online record ordinal.
    pub record_ordinal: super::DecisionRecordOrdinal,
    /// Event schema version.
    pub schema_version: u32,
    /// Neighborhood visit whose realized proposals entered refinement.
    pub root_producing_operator_visit: crate::OperatorVisitId,
    /// Exact backend candidates consumed from that visit.
    pub root_input_count: u64,
    /// Every normalized changed output in invocation and child order.
    pub nodes: Vec<RefinementOutputNode>,
    /// Every validated unchanged draft in exact visit and child order.
    pub unchanged_outputs: Vec<UnchangedRefinementOutput>,
    /// Changed outputs transactionally discarded by later drop or rollback.
    pub discarded_paths: Vec<crate::RefinementCandidatePath>,
    /// Every executed layer's exact live-frontier transition.
    pub layer_transitions: Vec<RefinementLayerTransition>,
    /// Canonical compatibility projection of transition rollback markers.
    pub rollback_boundaries: Vec<RefinementRollbackBoundary>,
    /// Retained final paths in final candidate order.
    pub retained: Vec<RetainedRefinementLineage>,
    /// Canonically ordered discarded convergence paths.
    pub aliases: Vec<crate::ConvergentRefinementAlias>,
}
