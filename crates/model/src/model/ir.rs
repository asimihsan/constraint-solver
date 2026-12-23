// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Normalized model declarations.

use serde::{Deserialize, Serialize};

use crate::{CandidateRef, EntityId};

use super::diagnostic::ModelValidationError;
use super::maps::{OutputMap, OutputMapEntry, SourceMap};
use super::numeric::NumericEncodingEvidence;
use super::objective::ObjectiveDecl;
use super::validate::validate_model_ir;

/// Public finite-domain variable declaration.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum VariableDecl {
    /// Boolean variable with domain `{0, 1}`.
    Bool {
        /// Stable variable ID.
        id: EntityId,
    },
    /// Integer variable with inclusive lower and upper bounds.
    BoundedInteger {
        /// Stable variable ID.
        id: EntityId,
        /// Inclusive lower bound.
        lower: i64,
        /// Inclusive upper bound.
        upper: i64,
    },
    /// Integer variable with an explicit finite value set.
    EnumeratedInteger {
        /// Stable variable ID.
        id: EntityId,
        /// Finite domain values.
        values: Vec<i64>,
    },
}

impl VariableDecl {
    /// Creates a boolean variable declaration.
    #[must_use]
    pub fn bool(id: impl Into<EntityId>) -> Self {
        Self::Bool { id: id.into() }
    }

    /// Creates a bounded integer variable declaration.
    #[must_use]
    pub fn bounded_integer(id: impl Into<EntityId>, lower: i64, upper: i64) -> Self {
        Self::BoundedInteger {
            id: id.into(),
            lower,
            upper,
        }
    }

    /// Creates an enumerated integer variable declaration.
    #[must_use]
    pub fn enumerated_integer(id: impl Into<EntityId>, values: Vec<i64>) -> Self {
        Self::EnumeratedInteger {
            id: id.into(),
            values,
        }
    }

    /// Returns the stable variable ID.
    #[must_use]
    pub const fn id(&self) -> &EntityId {
        match self {
            Self::Bool { id }
            | Self::BoundedInteger { id, .. }
            | Self::EnumeratedInteger { id, .. } => id,
        }
    }

    pub(crate) fn normalize(&mut self) {
        if let Self::EnumeratedInteger { values, .. } = self {
            values.sort_unstable();
            values.dedup();
        }
    }
}

/// One selectable choice candidate scoped to a choice item.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct ChoiceCandidateDecl {
    /// Stable candidate ID scoped to its item.
    pub id: EntityId,
}

impl ChoiceCandidateDecl {
    /// Creates a choice candidate declaration.
    #[must_use]
    pub fn new(id: impl Into<EntityId>) -> Self {
        Self { id: id.into() }
    }
}

/// A choice item whose supported lowering chooses exactly one candidate.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct ChoiceItemDecl {
    /// Stable item ID.
    pub id: EntityId,
    /// Selectable candidates in deterministic order.
    pub candidates: Vec<ChoiceCandidateDecl>,
}

impl ChoiceItemDecl {
    /// Creates a choice item declaration.
    #[must_use]
    pub fn new(id: impl Into<EntityId>, candidates: Vec<ChoiceCandidateDecl>) -> Self {
        Self {
            id: id.into(),
            candidates,
        }
    }

    pub(crate) fn normalize(&mut self) {
        self.candidates.sort();
    }
}

/// Hard constraint declaration over public model IDs.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum ConstraintDecl {
    /// All listed variables must take distinct values.
    AllDifferent {
        /// Variables that must receive pairwise distinct values.
        variables: Vec<EntityId>,
    },
    /// One variable must equal a constant.
    EqualsConstant {
        /// Variable constrained to a constant.
        variable: EntityId,
        /// Required constant value.
        value: i64,
    },
    /// Two variables must not be equal.
    NotEqual {
        /// First variable.
        left: EntityId,
        /// Second variable.
        right: EntityId,
    },
    /// A choice item must select exactly one candidate.
    ExactOne {
        /// Choice item constrained to exactly one selected candidate.
        item: EntityId,
    },
    /// Two choice candidates cannot be selected together.
    ForbiddenPair {
        /// First incompatible candidate.
        left: CandidateRef,
        /// Second incompatible candidate.
        right: CandidateRef,
    },
    /// Named hard constraint group used for diagnostics and lowering evidence.
    HardGroup {
        /// Stable group name.
        name: String,
        /// Constraints contained by the group.
        constraints: Vec<Self>,
    },
}

impl ConstraintDecl {
    /// Creates an all-different constraint.
    #[must_use]
    pub const fn all_different(variables: Vec<EntityId>) -> Self {
        Self::AllDifferent { variables }
    }

    /// Creates an equality-to-constant constraint.
    #[must_use]
    pub fn equals_constant(variable: impl Into<EntityId>, value: i64) -> Self {
        Self::EqualsConstant {
            variable: variable.into(),
            value,
        }
    }

    /// Creates a not-equal constraint.
    #[must_use]
    pub fn not_equal(left: impl Into<EntityId>, right: impl Into<EntityId>) -> Self {
        Self::NotEqual {
            left: left.into(),
            right: right.into(),
        }
    }

    /// Creates an exact-one choice constraint.
    #[must_use]
    pub fn exact_one(item: impl Into<EntityId>) -> Self {
        Self::ExactOne { item: item.into() }
    }

    /// Creates a forbidden pair constraint.
    #[must_use]
    pub const fn forbidden_pair(left: CandidateRef, right: CandidateRef) -> Self {
        Self::ForbiddenPair { left, right }
    }

    /// Creates a named hard constraint group.
    #[must_use]
    pub fn hard_group(name: impl Into<String>, constraints: Vec<Self>) -> Self {
        Self::HardGroup {
            name: name.into(),
            constraints,
        }
    }

    pub(crate) fn normalize(&mut self) {
        match self {
            Self::AllDifferent { variables } => {
                variables.sort();
            }
            Self::NotEqual { left, right } => {
                if right < left {
                    std::mem::swap(left, right);
                }
            }
            Self::ForbiddenPair { left, right } => {
                if right < left {
                    std::mem::swap(left, right);
                }
            }
            Self::HardGroup { constraints, .. } => {
                for constraint in constraints.iter_mut() {
                    constraint.normalize();
                }
                constraints.sort();
            }
            Self::EqualsConstant { .. } | Self::ExactOne { .. } => {}
        }
    }
}

/// Immutable normalized model emitted by [`crate::ModelBuilder`].
///
/// `ModelIr` is solver-independent. It records portable solver-side objective
/// estimates, but those estimates are not domain-authoritative scores for LNS
/// or repair acceptance. Domains must apply assignments and recompute their own
/// [`crate::MultiLevelScore`] before accepting candidate state changes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ModelIr {
    /// Stable model name.
    pub name: String,
    /// Finite-domain variable declarations in deterministic order.
    pub variables: Vec<VariableDecl>,
    /// Exact-one choice item declarations in deterministic order.
    pub choice_items: Vec<ChoiceItemDecl>,
    /// Hard constraints in deterministic order.
    pub constraints: Vec<ConstraintDecl>,
    /// Soft objective terms in deterministic order.
    pub objective_terms: Vec<ObjectiveDecl>,
    /// Source provenance map.
    pub source_map: SourceMap,
    /// Public-to-normalized output map.
    pub output_map: OutputMap,
    /// Structured numeric encoding evidence for domain measurements that were converted to solver integers.
    pub numeric_evidence: Vec<NumericEncodingEvidence>,
}

impl ModelIr {
    /// Creates an empty model IR.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            variables: Vec::new(),
            choice_items: Vec::new(),
            constraints: Vec::new(),
            objective_terms: Vec::new(),
            source_map: SourceMap::default(),
            output_map: OutputMap::default(),
            numeric_evidence: Vec::new(),
        }
    }

    /// Returns a deterministically ordered model.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        for variable in &mut self.variables {
            variable.normalize();
        }
        for item in &mut self.choice_items {
            item.normalize();
        }
        for constraint in &mut self.constraints {
            constraint.normalize();
        }
        self.variables.sort();
        self.choice_items.sort();
        self.constraints.sort();
        self.objective_terms.sort();
        self.numeric_evidence.sort();
        self.numeric_evidence.dedup();
        self.source_map.normalize();
        if self.output_map.entries.is_empty() {
            self.output_map.entries = self
                .variables
                .iter()
                .map(|variable| OutputMapEntry::new(variable.id().clone(), variable.id().clone()))
                .chain(
                    self.choice_items
                        .iter()
                        .map(|item| OutputMapEntry::new(item.id.clone(), item.id.clone())),
                )
                .collect();
        }
        self.output_map.normalize();
        self
    }

    /// Validates model invariants without invoking a backend.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        validate_model_ir(self)
    }
}
