// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Validation errors for scoped candidate-option repair assembly.

use evidence_schema::{FailureCause, FailureKind, OperandPolicy};

use crate::{CandidateSelectionValidationError, EntityId, LnsRepairBuildFailureKind};

use super::validation::CandidateSelectionRepairValidationFailure;

/// Fail-closed diagnostics for scoped candidate-selection repair assembly.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize, thiserror::Error)]
pub enum CandidateSelectionRepairAssemblyError {
    /// The full or scoped candidate-selection model is invalid.
    #[error("invalid candidate-selection repair model: {0}")]
    InvalidModel(#[from] CandidateSelectionValidationError),
    /// The selected neighborhood has no free items to repair.
    #[error("candidate-selection repair scope has no free items")]
    EmptyFreeScope,
    /// The selected candidate-selection repair scope has no decision items.
    #[error("candidate-selection repair scope has no decision items")]
    EmptyDecisionScope,
    /// A free neighborhood item is absent from the full option model.
    #[error("free repair item {item} is absent from the candidate-selection model")]
    MissingFreeItem {
        /// Missing free item.
        item: EntityId,
    },
    /// A free neighborhood item appears more than once.
    #[error("free repair item {item} appears more than once in the neighborhood scope")]
    DuplicateFreeItem {
        /// Duplicate free item.
        item: EntityId,
    },
    /// A decision item is absent from the full option model.
    #[error("decision repair item {item} is absent from the candidate-selection model")]
    MissingDecisionItem {
        /// Missing decision item.
        item: EntityId,
    },
    /// A decision item appears more than once.
    #[error("decision repair item {item} appears more than once in the decision scope")]
    DuplicateDecisionItem {
        /// Duplicate decision item.
        item: EntityId,
    },
    /// A frozen neighborhood item is absent from the full option model.
    #[error("frozen repair item {item} is absent from the candidate-selection model")]
    MissingFrozenItem {
        /// Missing frozen item.
        item: EntityId,
    },
    /// A frozen neighborhood item appears more than once.
    #[error("frozen repair item {item} appears more than once in the neighborhood scope")]
    DuplicateFrozenItem {
        /// Duplicate frozen item.
        item: EntityId,
    },
    /// A frozen decision item is absent from the full option model.
    #[error("frozen decision repair item {item} is absent from the candidate-selection model")]
    MissingFrozenDecisionItem {
        /// Missing frozen decision item.
        item: EntityId,
    },
    /// A frozen decision item appears more than once.
    #[error(
        "frozen decision repair item {item} appears more than once in the frozen decision scope"
    )]
    DuplicateFrozenDecisionItem {
        /// Duplicate frozen decision item.
        item: EntityId,
    },
    /// An item is both free and frozen in the same repair scope.
    #[error("repair item {item} is both free and frozen in the neighborhood scope")]
    FreeFrozenScopeOverlap {
        /// Overlapping item.
        item: EntityId,
    },
    /// A decision item is both free and frozen in the same repair model.
    #[error("decision repair item {item} is both free and frozen in the decision scope")]
    DecisionFrozenScopeOverlap {
        /// Overlapping decision item.
        item: EntityId,
    },
    /// A frozen item has no reference choice to attach.
    #[error("frozen repair item {item} has no reference candidate assignment")]
    MissingFrozenAssignment {
        /// Frozen item without a reference assignment.
        item: EntityId,
    },
    /// A frozen decision item has no reference choice to attach.
    #[error("frozen decision repair item {item} has no reference candidate assignment")]
    MissingFrozenDecisionAssignment {
        /// Frozen decision item without a reference assignment.
        item: EntityId,
    },
    /// A frozen reference choice is absent from the item's candidates.
    #[error("frozen repair item {item} selects missing reference candidate {candidate}")]
    MissingFrozenCandidate {
        /// Frozen item with an invalid reference choice.
        item: EntityId,
        /// Missing reference candidate.
        candidate: EntityId,
    },
    /// A frozen decision reference choice is absent from its item's candidates.
    #[error("frozen decision repair item {item} selects missing reference candidate {candidate}")]
    MissingFrozenDecisionCandidate {
        /// Frozen decision item with an invalid reference choice.
        item: EntityId,
        /// Missing reference candidate.
        candidate: EntityId,
    },
    /// Pruning against frozen context removed all candidates for a free item.
    #[error("free repair item {item} has no candidates after frozen-context pruning")]
    EmptyFreeCandidateSet {
        /// Free item emptied by pruning.
        item: EntityId,
    },
    /// Pruning against frozen context removed all candidates for a decision item.
    #[error("decision repair item {item} has no candidates after frozen-context pruning")]
    EmptyDecisionCandidateSet {
        /// Decision item emptied by pruning.
        item: EntityId,
    },
    /// Compound metadata references a candidate absent from the full source model.
    #[error("compound metadata references unknown candidate {candidate:?}")]
    UnknownCompoundCandidate {
        /// Unknown candidate reference.
        candidate: crate::CandidateRef,
    },
    /// Compound metadata appears more than once for a candidate.
    #[error("compound metadata appears more than once for candidate {candidate:?}")]
    DuplicateCompoundCandidate {
        /// Duplicate candidate reference.
        candidate: crate::CandidateRef,
    },
    /// Explicit compound repair scope lacks metadata for a final scoped candidate.
    #[error("compound metadata is missing for candidate {candidate:?}")]
    MissingCompoundCandidateMetadata {
        /// Candidate lacking explicit metadata.
        candidate: crate::CandidateRef,
    },
    /// Compound metadata changes an entity outside the selected free domain scope.
    #[error(
        "compound candidate {candidate:?} changes entity {entity} outside the free repair scope"
    )]
    CompoundChangedEntityOutsideScope {
        /// Candidate with invalid metadata.
        candidate: crate::CandidateRef,
        /// Out-of-scope domain entity.
        entity: EntityId,
    },
    /// Domain-supplied validation rejected the scoped repair assembly.
    #[error("candidate-selection repair validator failed: {failure}")]
    DomainValidation {
        /// Domain validation failure details.
        failure: CandidateSelectionRepairValidationFailure,
    },
}

/// Payload-free identity for candidate-selection assembly causes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum CandidateSelectionRepairAssemblyErrorKind {
    /// Identity of [`CandidateSelectionRepairAssemblyError::InvalidModel`].
    InvalidModel,
    /// Identity of [`CandidateSelectionRepairAssemblyError::EmptyFreeScope`].
    EmptyFreeScope,
    /// Identity of [`CandidateSelectionRepairAssemblyError::EmptyDecisionScope`].
    EmptyDecisionScope,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingFreeItem`].
    MissingFreeItem,
    /// Identity of [`CandidateSelectionRepairAssemblyError::DuplicateFreeItem`].
    DuplicateFreeItem,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingDecisionItem`].
    MissingDecisionItem,
    /// Identity of [`CandidateSelectionRepairAssemblyError::DuplicateDecisionItem`].
    DuplicateDecisionItem,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingFrozenItem`].
    MissingFrozenItem,
    /// Identity of [`CandidateSelectionRepairAssemblyError::DuplicateFrozenItem`].
    DuplicateFrozenItem,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingFrozenDecisionItem`].
    MissingFrozenDecisionItem,
    /// Identity of [`CandidateSelectionRepairAssemblyError::DuplicateFrozenDecisionItem`].
    DuplicateFrozenDecisionItem,
    /// Identity of [`CandidateSelectionRepairAssemblyError::FreeFrozenScopeOverlap`].
    FreeFrozenScopeOverlap,
    /// Identity of [`CandidateSelectionRepairAssemblyError::DecisionFrozenScopeOverlap`].
    DecisionFrozenScopeOverlap,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingFrozenAssignment`].
    MissingFrozenAssignment,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingFrozenDecisionAssignment`].
    MissingFrozenDecisionAssignment,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingFrozenCandidate`].
    MissingFrozenCandidate,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingFrozenDecisionCandidate`].
    MissingFrozenDecisionCandidate,
    /// Identity of [`CandidateSelectionRepairAssemblyError::EmptyFreeCandidateSet`].
    EmptyFreeCandidateSet,
    /// Identity of [`CandidateSelectionRepairAssemblyError::EmptyDecisionCandidateSet`].
    EmptyDecisionCandidateSet,
    /// Identity of [`CandidateSelectionRepairAssemblyError::UnknownCompoundCandidate`].
    UnknownCompoundCandidate,
    /// Identity of [`CandidateSelectionRepairAssemblyError::DuplicateCompoundCandidate`].
    DuplicateCompoundCandidate,
    /// Identity of [`CandidateSelectionRepairAssemblyError::MissingCompoundCandidateMetadata`].
    MissingCompoundCandidateMetadata,
    /// Identity of [`CandidateSelectionRepairAssemblyError::CompoundChangedEntityOutsideScope`].
    CompoundChangedEntityOutsideScope,
    /// Identity of [`CandidateSelectionRepairAssemblyError::DomainValidation`].
    DomainValidation,
}

impl FailureKind for CandidateSelectionRepairAssemblyErrorKind {
    type Class = LnsRepairBuildFailureKind;

    const ALL: &'static [Self] = &[
        Self::InvalidModel,
        Self::EmptyFreeScope,
        Self::EmptyDecisionScope,
        Self::MissingFreeItem,
        Self::DuplicateFreeItem,
        Self::MissingDecisionItem,
        Self::DuplicateDecisionItem,
        Self::MissingFrozenItem,
        Self::DuplicateFrozenItem,
        Self::MissingFrozenDecisionItem,
        Self::DuplicateFrozenDecisionItem,
        Self::FreeFrozenScopeOverlap,
        Self::DecisionFrozenScopeOverlap,
        Self::MissingFrozenAssignment,
        Self::MissingFrozenDecisionAssignment,
        Self::MissingFrozenCandidate,
        Self::MissingFrozenDecisionCandidate,
        Self::EmptyFreeCandidateSet,
        Self::EmptyDecisionCandidateSet,
        Self::UnknownCompoundCandidate,
        Self::DuplicateCompoundCandidate,
        Self::MissingCompoundCandidateMetadata,
        Self::CompoundChangedEntityOutsideScope,
        Self::DomainValidation,
    ];

    fn code(self) -> &'static str {
        match self {
            Self::InvalidModel => "constraint-solver.candidate-selection-repair.invalid-model",
            Self::EmptyFreeScope => "constraint-solver.candidate-selection-repair.empty-free-scope",
            Self::EmptyDecisionScope => {
                "constraint-solver.candidate-selection-repair.empty-decision-scope"
            }
            Self::MissingFreeItem => {
                "constraint-solver.candidate-selection-repair.missing-free-item"
            }
            Self::DuplicateFreeItem => {
                "constraint-solver.candidate-selection-repair.duplicate-free-item"
            }
            Self::MissingDecisionItem => {
                "constraint-solver.candidate-selection-repair.missing-decision-item"
            }
            Self::DuplicateDecisionItem => {
                "constraint-solver.candidate-selection-repair.duplicate-decision-item"
            }
            Self::MissingFrozenItem => {
                "constraint-solver.candidate-selection-repair.missing-frozen-item"
            }
            Self::DuplicateFrozenItem => {
                "constraint-solver.candidate-selection-repair.duplicate-frozen-item"
            }
            Self::MissingFrozenDecisionItem => {
                "constraint-solver.candidate-selection-repair.missing-frozen-decision-item"
            }
            Self::DuplicateFrozenDecisionItem => {
                "constraint-solver.candidate-selection-repair.duplicate-frozen-decision-item"
            }
            Self::FreeFrozenScopeOverlap => {
                "constraint-solver.candidate-selection-repair.free-frozen-scope-overlap"
            }
            Self::DecisionFrozenScopeOverlap => {
                "constraint-solver.candidate-selection-repair.decision-frozen-scope-overlap"
            }
            Self::MissingFrozenAssignment => {
                "constraint-solver.candidate-selection-repair.missing-frozen-assignment"
            }
            Self::MissingFrozenDecisionAssignment => {
                "constraint-solver.candidate-selection-repair.missing-frozen-decision-assignment"
            }
            Self::MissingFrozenCandidate => {
                "constraint-solver.candidate-selection-repair.missing-frozen-candidate"
            }
            Self::MissingFrozenDecisionCandidate => {
                "constraint-solver.candidate-selection-repair.missing-frozen-decision-candidate"
            }
            Self::EmptyFreeCandidateSet => {
                "constraint-solver.candidate-selection-repair.empty-free-candidate-set"
            }
            Self::EmptyDecisionCandidateSet => {
                "constraint-solver.candidate-selection-repair.empty-decision-candidate-set"
            }
            Self::UnknownCompoundCandidate => {
                "constraint-solver.candidate-selection-repair.unknown-compound-candidate"
            }
            Self::DuplicateCompoundCandidate => {
                "constraint-solver.candidate-selection-repair.duplicate-compound-candidate"
            }
            Self::MissingCompoundCandidateMetadata => {
                "constraint-solver.candidate-selection-repair.missing-compound-candidate-metadata"
            }
            Self::CompoundChangedEntityOutsideScope => {
                "constraint-solver.candidate-selection-repair.compound-changed-entity-outside-scope"
            }
            Self::DomainValidation => {
                "constraint-solver.candidate-selection-repair.domain-validation"
            }
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|kind| kind.code() == code)
    }

    fn class(self) -> LnsRepairBuildFailureKind {
        match self {
            Self::InvalidModel => LnsRepairBuildFailureKind::InvalidModel,
            Self::MissingFrozenAssignment
            | Self::MissingFrozenDecisionAssignment
            | Self::MissingFrozenCandidate
            | Self::MissingFrozenDecisionCandidate => {
                LnsRepairBuildFailureKind::InvalidReferenceAssignment
            }
            Self::DomainValidation => LnsRepairBuildFailureKind::DomainValidation,
            Self::EmptyFreeScope
            | Self::EmptyDecisionScope
            | Self::MissingFreeItem
            | Self::DuplicateFreeItem
            | Self::MissingDecisionItem
            | Self::DuplicateDecisionItem
            | Self::MissingFrozenItem
            | Self::DuplicateFrozenItem
            | Self::MissingFrozenDecisionItem
            | Self::DuplicateFrozenDecisionItem
            | Self::FreeFrozenScopeOverlap
            | Self::DecisionFrozenScopeOverlap
            | Self::EmptyFreeCandidateSet
            | Self::EmptyDecisionCandidateSet
            | Self::UnknownCompoundCandidate
            | Self::DuplicateCompoundCandidate
            | Self::MissingCompoundCandidateMetadata
            | Self::CompoundChangedEntityOutsideScope => {
                LnsRepairBuildFailureKind::InvalidNeighborhood
            }
        }
    }

    fn operand_policy(self) -> OperandPolicy {
        OperandPolicy::Evidence
    }
}

impl FailureCause for CandidateSelectionRepairAssemblyError {
    type Kind = CandidateSelectionRepairAssemblyErrorKind;

    fn kind(&self) -> Self::Kind {
        match self {
            Self::InvalidModel(_) => CandidateSelectionRepairAssemblyErrorKind::InvalidModel,
            Self::EmptyFreeScope => CandidateSelectionRepairAssemblyErrorKind::EmptyFreeScope,
            Self::EmptyDecisionScope => {
                CandidateSelectionRepairAssemblyErrorKind::EmptyDecisionScope
            }
            Self::MissingFreeItem { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingFreeItem
            }
            Self::DuplicateFreeItem { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::DuplicateFreeItem
            }
            Self::MissingDecisionItem { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingDecisionItem
            }
            Self::DuplicateDecisionItem { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::DuplicateDecisionItem
            }
            Self::MissingFrozenItem { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingFrozenItem
            }
            Self::DuplicateFrozenItem { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::DuplicateFrozenItem
            }
            Self::MissingFrozenDecisionItem { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingFrozenDecisionItem
            }
            Self::DuplicateFrozenDecisionItem { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::DuplicateFrozenDecisionItem
            }
            Self::FreeFrozenScopeOverlap { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::FreeFrozenScopeOverlap
            }
            Self::DecisionFrozenScopeOverlap { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::DecisionFrozenScopeOverlap
            }
            Self::MissingFrozenAssignment { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingFrozenAssignment
            }
            Self::MissingFrozenDecisionAssignment { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingFrozenDecisionAssignment
            }
            Self::MissingFrozenCandidate { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingFrozenCandidate
            }
            Self::MissingFrozenDecisionCandidate { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingFrozenDecisionCandidate
            }
            Self::EmptyFreeCandidateSet { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::EmptyFreeCandidateSet
            }
            Self::EmptyDecisionCandidateSet { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::EmptyDecisionCandidateSet
            }
            Self::UnknownCompoundCandidate { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::UnknownCompoundCandidate
            }
            Self::DuplicateCompoundCandidate { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::DuplicateCompoundCandidate
            }
            Self::MissingCompoundCandidateMetadata { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::MissingCompoundCandidateMetadata
            }
            Self::CompoundChangedEntityOutsideScope { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::CompoundChangedEntityOutsideScope
            }
            Self::DomainValidation { .. } => {
                CandidateSelectionRepairAssemblyErrorKind::DomainValidation
            }
        }
    }
}

impl CandidateSelectionRepairAssemblyError {
    /// Converts this complete typed cause into an LNS build failure.
    #[must_use]
    pub fn into_lns_build_failure(self) -> crate::LnsRepairBuildFailure {
        crate::LnsRepairBuildFailure::from_cause(self)
    }
}
