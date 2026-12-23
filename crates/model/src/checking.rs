// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Independent checker contracts for solver-emitted assignments.
//!
//! These checkers intentionally live outside the exact and candidate-selection
//! backend modules. They validate public assignments as evidence before tests,
//! examples, or future benchmarks score or compare solver output.

use serde::{Deserialize, Serialize};

pub use crate::ids::AssignmentId;
use crate::{CandidateRef, CandidateSelectionProblem, CpModel, EntityId, EvaluatedScore};

mod candidate;
mod cp;

pub use candidate::check_candidate_selection_assignment;
pub use cp::check_cp_assignment;

/// Assignment target checked by an independent checker.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum CheckTarget {
    /// Finite-domain CP assignment for a model.
    FiniteDomainCp {
        /// Model name.
        model: String,
        /// Assignment identifier.
        assignment: AssignmentId,
    },
    /// Candidate-selection assignment for a problem.
    CandidateSelection {
        /// Problem name.
        problem: String,
        /// Assignment identifier.
        assignment: AssignmentId,
    },
}

impl CheckTarget {
    fn cp(model: &CpModel, assignment: AssignmentId) -> Self {
        Self::FiniteDomainCp {
            model: model.name.clone(),
            assignment,
        }
    }

    fn candidate(problem: &CandidateSelectionProblem, assignment: AssignmentId) -> Self {
        Self::CandidateSelection {
            problem: problem.name.clone(),
            assignment,
        }
    }
}

/// Machine-readable checker invariant.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[non_exhaustive]
pub enum CheckInvariant {
    /// The input model or problem itself must be valid.
    ProblemValid,
    /// Every variable or item must be assigned exactly once.
    CompleteAssignment,
    /// Assignment keys must belong to the model or problem.
    KnownAssignmentEntity,
    /// Assigned values must belong to finite domains.
    DomainMembership,
    /// CP `all-different` constraint.
    AllDifferent,
    /// CP equality-to-constant constraint.
    EqualsConstant,
    /// CP not-equal constraint.
    NotEqual,
    /// Candidate selection must choose a known candidate.
    KnownCandidateChoice,
    /// Candidate selection must avoid hard conflicts.
    CandidateConflict,
    /// Reported solve status must agree with oracle evidence.
    OracleStatus,
    /// Reported score must match checker recomputation.
    ReportedScore,
}

/// Machine-readable checker failure category.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[non_exhaustive]
pub enum CheckFailureKind {
    /// Model or problem input is invalid.
    InvalidProblem,
    /// A required assignment entry is missing.
    MissingAssignment,
    /// Assignment contains an unknown variable or item.
    UnknownAssignmentEntity,
    /// Assigned value or candidate is outside the declared domain.
    InvalidAssignedValue,
    /// A hard model or candidate-selection constraint is violated.
    ConstraintViolation,
    /// A solver report claims a status contradicted by oracle evidence.
    FalseStatusClaim,
    /// A solver report score differs from checker recomputation.
    ScoreMismatch,
}

/// One independent checker failure with enough context to debug it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CheckFailure {
    /// Assignment target being checked.
    pub target: CheckTarget,
    /// Failure category.
    pub kind: CheckFailureKind,
    /// Violated invariant.
    pub invariant: CheckInvariant,
    /// Human-readable diagnostic.
    pub message: String,
    /// Related model or item IDs.
    pub entity_ids: Vec<EntityId>,
    /// Related candidate references.
    pub candidate_refs: Vec<CandidateRef>,
}

impl CheckFailure {
    pub(crate) fn new(
        target: &CheckTarget,
        kind: CheckFailureKind,
        invariant: CheckInvariant,
        message: impl Into<String>,
    ) -> Self {
        Self {
            target: target.clone(),
            kind,
            invariant,
            message: message.into(),
            entity_ids: Vec::new(),
            candidate_refs: Vec::new(),
        }
    }

    fn with_entities(mut self, entity_ids: Vec<EntityId>) -> Self {
        self.entity_ids = entity_ids;
        self
    }

    fn with_candidate_refs(mut self, candidate_refs: Vec<CandidateRef>) -> Self {
        self.candidate_refs = candidate_refs;
        self
    }
}

/// Result of independently checking one solver-emitted assignment.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AssignmentCheckReport {
    /// Checked target.
    pub target: CheckTarget,
    /// Whether no checker failures were found.
    pub valid: bool,
    /// Independently recomputed solver-side score when available.
    pub score: Option<EvaluatedScore>,
    /// Checker failures.
    pub failures: Vec<CheckFailure>,
}

impl AssignmentCheckReport {
    const fn new(
        target: CheckTarget,
        score: Option<EvaluatedScore>,
        failures: Vec<CheckFailure>,
    ) -> Self {
        Self {
            target,
            valid: failures.is_empty(),
            score,
            failures,
        }
    }
}
