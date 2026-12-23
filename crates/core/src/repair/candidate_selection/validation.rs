// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Domain validation hooks for scoped candidate-option repair.

#![allow(
    clippy::pub_with_shorthand,
    reason = "rustfmt rewrites pub(in super) to pub(super), while plain pub would leak helper constructors"
)]

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{
    CandidateRef, CandidateSelectionAssignment, CandidateSelectionProblem, EntityId, ViolationKey,
};

use super::{super::NeighborhoodScope, CompoundRepairCandidate, FrozenConflictPruning};

/// Domain-owned validation hook for scoped candidate-selection repair assembly.
///
/// Implementors can capture domain state by reference and check invariants that
/// are not part of the generic solver-owned candidate-selection model, such as
/// route geometry, placement metadata, or source-option provenance.
///
/// Return [`CandidateSelectionRepairValidationFailure`] for deterministic,
/// typed diagnostics. Avoid panicking inside validators; validation failures
/// should be ordinary solver evidence that a caller can log, test, or convert
/// into a more specific integration task.
pub trait CandidateSelectionRepairValidator {
    /// Validates a fully scoped repair assembly view.
    fn validate(
        &self,
        context: CandidateSelectionRepairValidationContext<'_>,
    ) -> Result<(), CandidateSelectionRepairValidationFailure>;
}

impl<F> CandidateSelectionRepairValidator for F
where
    F: for<'repair> Fn(
        CandidateSelectionRepairValidationContext<'repair>,
    ) -> Result<(), CandidateSelectionRepairValidationFailure>,
{
    fn validate(
        &self,
        context: CandidateSelectionRepairValidationContext<'_>,
    ) -> Result<(), CandidateSelectionRepairValidationFailure> {
        self(context)
    }
}

/// Borrowed view supplied to domain validation callbacks.
///
/// The view exposes both the full domain-generated option model and the scoped
/// repair model derived by the solver. Use it to verify that domain metadata,
/// source provenance, or geometry indices still line up with the candidate IDs
/// that the repair backend will see.
#[derive(Clone, Copy, Debug)]
pub struct CandidateSelectionRepairValidationContext<'repair> {
    full_problem: &'repair CandidateSelectionProblem,
    reference_assignment: &'repair CandidateSelectionAssignment,
    scope: &'repair NeighborhoodScope,
    decision_items: &'repair [EntityId],
    frozen_decision_items: &'repair [EntityId],
    scoped_problem: &'repair CandidateSelectionProblem,
    frozen_assignment: &'repair CandidateSelectionAssignment,
    frozen_conflict_pruning: &'repair FrozenConflictPruning,
    compound_candidates: &'repair [CompoundRepairCandidate],
}

impl<'repair> CandidateSelectionRepairValidationContext<'repair> {
    #[expect(
        clippy::too_many_arguments,
        reason = "constructor gathers one borrowed validation view without allocation"
    )]
    pub(super) const fn new(
        full_problem: &'repair CandidateSelectionProblem,
        reference_assignment: &'repair CandidateSelectionAssignment,
        scope: &'repair NeighborhoodScope,
        decision_items: &'repair [EntityId],
        frozen_decision_items: &'repair [EntityId],
        scoped_problem: &'repair CandidateSelectionProblem,
        frozen_assignment: &'repair CandidateSelectionAssignment,
        frozen_conflict_pruning: &'repair FrozenConflictPruning,
        compound_candidates: &'repair [CompoundRepairCandidate],
    ) -> Self {
        Self {
            full_problem,
            reference_assignment,
            scope,
            decision_items,
            frozen_decision_items,
            scoped_problem,
            frozen_assignment,
            frozen_conflict_pruning,
            compound_candidates,
        }
    }

    /// Full domain-owned candidate-selection model before repair scoping.
    #[must_use]
    pub const fn full_problem(&self) -> &'repair CandidateSelectionProblem {
        self.full_problem
    }

    /// Reference assignment supplied by the domain.
    #[must_use]
    pub const fn reference_assignment(&self) -> &'repair CandidateSelectionAssignment {
        self.reference_assignment
    }

    /// Neighborhood scope requested for this repair.
    #[must_use]
    pub const fn scope(&self) -> &'repair NeighborhoodScope {
        self.scope
    }

    /// Candidate-selection items assigned by the repair backend.
    #[must_use]
    pub const fn decision_items(&self) -> &'repair [EntityId] {
        self.decision_items
    }

    /// Frozen candidate-selection items used for reference-assignment pruning.
    #[must_use]
    pub const fn frozen_decision_items(&self) -> &'repair [EntityId] {
        self.frozen_decision_items
    }

    /// Derived candidate-selection repair model after decision scoping and pruning.
    #[must_use]
    pub const fn scoped_problem(&self) -> &'repair CandidateSelectionProblem {
        self.scoped_problem
    }

    /// Frozen reference assignment attached to the repair subproblem.
    #[must_use]
    pub const fn frozen_assignment(&self) -> &'repair CandidateSelectionAssignment {
        self.frozen_assignment
    }

    /// Free candidates pruned because they conflict with frozen reference choices.
    #[must_use]
    pub const fn frozen_conflict_pruning(&self) -> &'repair FrozenConflictPruning {
        self.frozen_conflict_pruning
    }

    /// Explicit compound candidate metadata attached to the scoped model.
    #[must_use]
    pub const fn compound_candidates(&self) -> &'repair [CompoundRepairCandidate] {
        self.compound_candidates
    }
}

/// Typed domain validation failure emitted by a repair validator.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CandidateSelectionRepairValidationFailure {
    /// Stable domain validation key.
    pub key: ViolationKey,
    /// Severity suitable for deterministic sorting or escalation.
    pub severity: i64,
    /// Related entities, if any.
    pub entity_ids: Vec<EntityId>,
    /// Related candidate references, if any.
    pub candidate_refs: Vec<CandidateRef>,
}

impl CandidateSelectionRepairValidationFailure {
    /// Creates a typed domain validation failure.
    #[must_use]
    pub fn new(key: impl Into<ViolationKey>) -> Self {
        Self {
            key: key.into(),
            severity: 1,
            entity_ids: Vec::new(),
            candidate_refs: Vec::new(),
        }
    }

    /// Sets validation severity.
    #[must_use]
    pub const fn with_severity(mut self, severity: i64) -> Self {
        self.severity = severity;
        self
    }

    /// Attaches related entity IDs.
    #[must_use]
    pub fn with_entities(mut self, entity_ids: Vec<EntityId>) -> Self {
        self.entity_ids = entity_ids;
        self
    }

    /// Attaches related candidate references.
    #[must_use]
    pub fn with_candidate_refs(mut self, candidate_refs: Vec<CandidateRef>) -> Self {
        self.candidate_refs = candidate_refs;
        self
    }
}

impl fmt::Display for CandidateSelectionRepairValidationFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (severity {})", self.key, self.severity)
    }
}
