// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Structured model diagnostics.

use serde::{Deserialize, Serialize};

use crate::EntityId;

use super::maps::ModelSourceId;

/// Machine-readable model validation issue kind.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum ModelDiagnosticKind {
    /// A stable public ID is declared more than once.
    DuplicateId,
    /// A soft objective term is declared more than once.
    DuplicateObjectiveTerm,
    /// A candidate ID is duplicated within a choice item.
    DuplicateCandidateId,
    /// A variable domain is empty.
    EmptyDomain,
    /// A choice item has no candidates.
    EmptyChoiceItem,
    /// A bounded integer lower bound is greater than its upper bound.
    ImpossibleBounds,
    /// A constraint or objective references a missing variable.
    DanglingVariableReference,
    /// A constraint or objective references a missing choice item or candidate.
    DanglingChoiceReference,
    /// A source or output map entry references a missing normalized entity.
    DanglingMapReference,
    /// A named hard group is missing a name or child constraints.
    EmptyHardGroup,
    /// A soft objective uses a negative weight.
    NegativeObjectiveWeight,
    /// A soft objective contribution cannot fit in `i64`.
    ObjectiveOverflow,
    /// A soft objective is missing typed source evidence.
    MissingObjectiveProvenance,
    /// An objective shape is not supported by the portable model layer.
    UnsupportedObjective,
}

/// Deterministic structured validation diagnostic.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct ModelDiagnostic {
    /// Machine-readable issue kind.
    pub kind: ModelDiagnosticKind,
    /// Stable human-readable diagnostic text.
    pub message: String,
    /// Source IDs associated with this issue when provenance is available.
    pub source_ids: Vec<ModelSourceId>,
    /// Model entity IDs associated with this issue.
    pub entity_ids: Vec<EntityId>,
}

impl ModelDiagnostic {
    pub(crate) fn new(
        kind: ModelDiagnosticKind,
        message: impl Into<String>,
        source_ids: Vec<ModelSourceId>,
        entity_ids: Vec<EntityId>,
    ) -> Self {
        Self {
            kind,
            message: message.into(),
            source_ids,
            entity_ids,
        }
    }
}

/// Validation error containing all deterministic model diagnostics.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{count} model validation diagnostic(s)", count = diagnostics.len())]
pub struct ModelValidationError {
    diagnostics: Vec<ModelDiagnostic>,
}

impl ModelValidationError {
    /// Creates a validation error from deterministic diagnostics.
    #[must_use]
    pub const fn new(diagnostics: Vec<ModelDiagnostic>) -> Self {
        Self { diagnostics }
    }

    /// Returns all validation diagnostics.
    #[must_use]
    pub fn diagnostics(&self) -> &[ModelDiagnostic] {
        &self.diagnostics
    }

    /// Consumes the error and returns its diagnostics.
    #[must_use]
    pub fn into_diagnostics(self) -> Vec<ModelDiagnostic> {
        self.diagnostics
    }
}
