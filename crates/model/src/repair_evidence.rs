// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Typed evidence emitted by repair assembly and repair backends.

#[path = "repair_evidence/label.rs"]
mod label;

use serde::{Deserialize, Serialize};

use crate::{
    BackendEvidence, BackendSlot, CandidateRef, CandidateSelectionValidationCause, CpSolveBudget,
    EntityId, FeatureKey, RegionKey, RepairAssignmentFingerprint, RepairBackendDispatchReason,
    RepairCandidateId, RepairMode, RepairModelKind, RepairPoolStatus, SelectorId, SourceLabel,
    ViolationKey,
};

/// Typed repair evidence for reports, LNS iterations, and diagnostics.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RepairEvidence {
    /// A repair assembly was created for a named scope.
    RepairAssembly {
        /// Stable repair scope name.
        name: String,
    },
    /// Backend budget selected for the repair attempt.
    RepairBudget {
        /// Budget selected for the repair backend.
        budget: CpSolveBudget,
    },
    /// Repair intent selected for the attempt.
    RepairMode {
        /// Repair intent requested from the backend.
        mode: RepairMode,
    },
    /// Repair model family attached to the subproblem.
    RepairModel {
        /// Repair model family, or absent when no model was attached.
        kind: Option<RepairModelKind>,
    },
    /// Stable name of the attached repair model.
    RepairModelName {
        /// Stable repair model name.
        name: String,
    },
    /// Repair model item.
    RepairItem {
        /// Stable item entity ID.
        item: EntityId,
    },
    /// Repair model candidate for an item.
    RepairCandidate {
        /// Stable item entity ID.
        item: EntityId,
        /// Candidate ID available for the item.
        candidate: EntityId,
    },
    /// Hard conflict between two candidate choices.
    RepairConflict {
        /// First conflicting candidate choice.
        left: CandidateRef,
        /// Second conflicting candidate choice.
        right: CandidateRef,
    },
    /// Weighted candidate cost contribution.
    RepairCost {
        /// Cost feature key.
        feature: FeatureKey,
        /// Candidate choice receiving the cost.
        candidate: CandidateRef,
    },
    /// Weighted candidate-tuple cost contribution.
    RepairTupleCost {
        /// Cost feature key.
        feature: FeatureKey,
        /// Candidates in the soft interaction.
        candidates: Vec<CandidateRef>,
    },
    /// Full candidate-selection source model used for scoped repair assembly.
    CandidateSelectionRepairSourceModel {
        /// Stable source model name.
        name: String,
    },
    /// Candidate-selection repair model validation failed with typed operands.
    CandidateSelectionRepairInvalidModel {
        /// Structured validation cause retained for downstream diagnosis.
        cause: CandidateSelectionValidationCause,
    },
    /// Number of scoped candidate-selection items emitted for repair.
    ScopedCandidateSelectionItemCount {
        /// Number of scoped items.
        count: u64,
    },
    /// Number of scoped candidate-selection candidates emitted for repair.
    ScopedCandidateSelectionCandidateCount {
        /// Number of scoped candidates.
        count: u64,
    },
    /// Number of scoped candidate-selection conflicts emitted for repair.
    ScopedCandidateSelectionConflictCount {
        /// Number of scoped hard conflicts.
        count: u64,
    },
    /// Number of scoped candidate-selection costs emitted for repair.
    ScopedCandidateSelectionCostCount {
        /// Number of scoped costs.
        count: u64,
    },
    /// Number of scoped candidate-selection tuple costs emitted for repair.
    ScopedCandidateSelectionTupleCostCount {
        /// Number of scoped tuple costs.
        count: u64,
    },
    /// Number of frozen reference candidate selections attached to repair.
    FrozenCandidateSelectionAssignmentCount {
        /// Number of frozen reference choices.
        count: u64,
    },
    /// Number of free candidates pruned by frozen reference context.
    CandidateSelectionFrozenConflictPrunedCandidateCount {
        /// Number of distinct free candidates pruned.
        count: u64,
    },
    /// Number of frozen-context conflict pairs that caused pruning.
    CandidateSelectionFrozenConflictPrunedPairCount {
        /// Number of free/frozen conflict pairs observed.
        count: u64,
    },
    /// Free candidate pruned because it conflicts with frozen reference context.
    CandidateSelectionFrozenConflictPruned {
        /// Free candidate removed from the scoped repair model.
        pruned: CandidateRef,
        /// Frozen reference candidate that made the free candidate infeasible.
        frozen: CandidateRef,
    },
    /// Scoped candidate-selection repair had no free items to repair.
    CandidateSelectionRepairEmptyFreeScope,
    /// A free repair item is absent from the source candidate-selection model.
    CandidateSelectionRepairMissingFreeItem {
        /// Missing free item.
        item: EntityId,
    },
    /// A free repair item appears more than once in the selected scope.
    CandidateSelectionRepairDuplicateFreeItem {
        /// Duplicate free item.
        item: EntityId,
    },
    /// A frozen repair item is absent from the source candidate-selection model.
    CandidateSelectionRepairMissingFrozenItem {
        /// Missing frozen item.
        item: EntityId,
    },
    /// A frozen repair item appears more than once in the selected scope.
    CandidateSelectionRepairDuplicateFrozenItem {
        /// Duplicate frozen item.
        item: EntityId,
    },
    /// A repair item is both free and frozen in the selected scope.
    CandidateSelectionRepairFreeFrozenScopeOverlap {
        /// Overlapping item.
        item: EntityId,
    },
    /// A frozen repair item has no reference assignment.
    CandidateSelectionRepairMissingFrozenAssignment {
        /// Frozen item without reference assignment.
        item: EntityId,
    },
    /// A frozen repair item selects a reference candidate absent from its item.
    CandidateSelectionRepairMissingFrozenCandidate {
        /// Frozen item with the invalid reference choice.
        item: EntityId,
        /// Missing reference candidate.
        candidate: EntityId,
    },
    /// Frozen-context pruning removed all candidates for a free item.
    CandidateSelectionRepairEmptyFreeCandidateSet {
        /// Free item emptied by pruning.
        item: EntityId,
    },
    /// Domain-supplied validation rejected a scoped candidate-selection repair.
    CandidateSelectionRepairDomainValidation {
        /// Stable validation key.
        key: ViolationKey,
        /// Validation severity.
        severity: i64,
        /// Related entities.
        entity_ids: Vec<EntityId>,
        /// Related candidate references.
        candidate_refs: Vec<CandidateRef>,
    },
    /// Candidate-selection repair had no decision items to assign.
    CandidateSelectionRepairEmptyDecisionScope,
    /// A decision item is absent from the source candidate-selection model.
    CandidateSelectionRepairMissingDecisionItem {
        /// Missing decision item.
        item: EntityId,
    },
    /// A decision item appears more than once in the decision scope.
    CandidateSelectionRepairDuplicateDecisionItem {
        /// Duplicate decision item.
        item: EntityId,
    },
    /// A frozen decision item appears more than once in the frozen decision scope.
    CandidateSelectionRepairDuplicateFrozenDecisionItem {
        /// Duplicate frozen decision item.
        item: EntityId,
    },
    /// A decision item is both free and frozen in the same scoped repair model.
    CandidateSelectionRepairDecisionFrozenScopeOverlap {
        /// Overlapping decision item.
        item: EntityId,
    },
    /// A frozen decision item is absent from the source candidate-selection model.
    CandidateSelectionRepairMissingFrozenDecisionItem {
        /// Missing frozen decision item.
        item: EntityId,
    },
    /// A frozen decision item has no reference assignment.
    CandidateSelectionRepairMissingFrozenDecisionAssignment {
        /// Frozen decision item without reference assignment.
        item: EntityId,
    },
    /// A frozen decision item selects a reference candidate absent from its item.
    CandidateSelectionRepairMissingFrozenDecisionCandidate {
        /// Frozen decision item with the invalid reference choice.
        item: EntityId,
        /// Missing reference candidate.
        candidate: EntityId,
    },
    /// Frozen-context pruning removed all candidates for a decision item.
    CandidateSelectionRepairEmptyDecisionCandidateSet {
        /// Decision item emptied by pruning.
        item: EntityId,
    },
    /// Compound metadata references a candidate absent from the full source model.
    CandidateSelectionRepairUnknownCompoundCandidate {
        /// Unknown candidate reference.
        candidate: CandidateRef,
    },
    /// Compound metadata appears more than once for the same candidate.
    CandidateSelectionRepairDuplicateCompoundCandidate {
        /// Duplicate candidate reference.
        candidate: CandidateRef,
    },
    /// Synthetic decision scope is missing explicit metadata for a final scoped candidate.
    CandidateSelectionRepairMissingCompoundCandidateMetadata {
        /// Candidate lacking explicit metadata.
        candidate: CandidateRef,
    },
    /// Compound metadata says a candidate changes an entity outside the free repair scope.
    CandidateSelectionRepairCompoundChangedEntityOutsideScope {
        /// Candidate with invalid changed-entity metadata.
        candidate: CandidateRef,
        /// Entity outside the free domain scope.
        entity: EntityId,
    },
    /// Number of candidate-selection decision items assigned by the repair backend.
    CandidateSelectionDecisionItemCount {
        /// Number of decision items.
        count: u64,
    },
    /// Number of compound candidate metadata records preserved in the subproblem.
    CandidateSelectionCompoundCandidateMetadataCount {
        /// Number of compound metadata records.
        count: u64,
    },
    /// Domain entities explicitly changed by one compound candidate.
    CandidateSelectionCompoundCandidateChangedEntities {
        /// Compound candidate reference.
        candidate: CandidateRef,
        /// Domain entities changed if the candidate is selected.
        changed_entities: Vec<EntityId>,
    },
    /// Source label attached to one compound candidate.
    CandidateSelectionCompoundCandidateSource {
        /// Compound candidate reference.
        candidate: CandidateRef,
        /// Source that generated the candidate.
        label: SourceLabel,
    },
    /// Dirty region attached to one compound candidate.
    CandidateSelectionCompoundCandidateDirtyRegion {
        /// Compound candidate reference.
        candidate: CandidateRef,
        /// Dirty region covered if the candidate is selected.
        region: RegionKey,
    },
    /// Neighborhood selector identity.
    Selector {
        /// Stable selector identifier.
        id: SelectorId,
    },
    /// Domain reason for selecting the neighborhood.
    NeighborhoodReason {
        /// Domain reason for selecting the neighborhood.
        reason: String,
    },
    /// Dirty region covered by the neighborhood.
    DirtyRegion {
        /// Stable dirty-region key.
        region: RegionKey,
    },
    /// Source stream that generated a neighborhood or option set.
    SourceLabel {
        /// Stable source label.
        label: SourceLabel,
    },
    /// Domain-specific evidence that has no solver-owned structure yet.
    DomainLabel {
        /// Domain-specific label.
        label: String,
    },
    /// Candidate-selection backend repaired a named subproblem.
    CandidateSelectionRepair {
        /// Repaired subproblem name.
        name: String,
    },
    /// Repair-pool completion status for a batch-capable repair attempt.
    RepairPoolStatus {
        /// Whether the backend exhausted, truncated, limited, or could not
        /// support the requested repair candidate pool.
        status: RepairPoolStatus,
    },
    /// Number of repair candidates requested from the backend.
    RepairPoolRequestedCandidateCount {
        /// Requested maximum candidate count.
        count: u64,
    },
    /// Number of distinct repair candidates returned by the backend adapter.
    RepairPoolReturnedCandidateCount {
        /// Returned candidate count.
        count: u64,
    },
    /// Number of duplicate repair assignments removed before LNS evaluation.
    RepairPoolDeduplicatedCandidateCount {
        /// Duplicate assignment count.
        count: u64,
    },
    /// Number of repair candidates evaluated by LNS against domain state.
    RepairPoolEvaluatedCandidateCount {
        /// Evaluated candidate count.
        count: u64,
    },
    /// Backend rank for one candidate inside its repair pool.
    RepairPoolCandidateRank {
        /// Stable repair candidate ID.
        candidate: RepairCandidateId,
        /// Zero-based backend rank after solver-score and stable-ID ordering.
        rank: u64,
    },
    /// Scoped assignment fingerprint for one repair-pool candidate.
    RepairPoolAssignmentFingerprint {
        /// Stable repair candidate ID.
        candidate: RepairCandidateId,
        /// Backend-neutral scoped assignment fingerprint.
        fingerprint: RepairAssignmentFingerprint,
    },
    /// Heuristic backend repaired a named subproblem.
    HeuristicRepair {
        /// Repaired subproblem name.
        name: String,
    },
    /// Backend-specific diagnostic evidence.
    BackendDiagnostic {
        /// Backend-specific diagnostic label.
        label: String,
    },
    /// Structured backend evidence forwarded through repair.
    Backend {
        /// Backend evidence emitted by the nested solver.
        evidence: BackendEvidence,
    },
    /// Backend selected for one concrete repair subproblem before search.
    RepairBackendDispatch {
        /// Backend that received the one allowed solve invocation.
        selected_backend: BackendSlot,
        /// Typed selection reason.
        reason: RepairBackendDispatchReason,
    },
    /// LNS removed assignments outside the selected neighborhood.
    LnsFilteredOutOfNeighborhoodAssignments {
        /// Number of backend assignments outside the active neighborhood.
        count: u64,
    },
    /// Repair batch candidate assignment was scoped to the selected entities.
    RepairAssignmentScoped {
        /// Number of backend assignments removed before domain application.
        ignored_count: u64,
    },
}

impl From<BackendEvidence> for RepairEvidence {
    fn from(evidence: BackendEvidence) -> Self {
        Self::Backend { evidence }
    }
}
