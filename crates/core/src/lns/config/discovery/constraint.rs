// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Stable identities and typed descriptors for configuration constraints.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Stable solver-owned identity shared by validation and discovery.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LnsConfigConstraintId(String);

impl LnsConfigConstraintId {
    /// Creates an identity from its stable serialized spelling.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the stable serialized spelling.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LnsConfigConstraintId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Closed family of authoring and cross-field constraints.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigConstraintKind {
    /// A scalar lies in an inclusive legal range.
    ScalarInclusiveRange,
    /// A field is meaningful only when a variant is active.
    VariantActivation,
    /// Archive-backed restart requires positive archive capacity.
    ArchiveRestartRequiresCapacity,
    /// A selector's minimum weight cannot exceed its initial weight.
    MinimumWeightAtMostInitial,
    /// Reserved draft attempts cover the retained-output maximum.
    DraftAttemptsCoverOutputs,
    /// An enabled schedule entry retains at least one output.
    EnabledOutputPositive,
    /// A configured schedule stable ID is nonempty.
    StableIdNonEmpty,
    /// Stable IDs are unique within one ordered schedule.
    StableIdUnique,
    /// Composed refinement multiplicity fits in `u64`.
    RefinementMultiplicityFitsU64,
    /// A termination target is model feasible.
    ModelFeasibleTarget,
    /// Threshold score levels exactly cover the configured score schema.
    ThresholdScoreSchemaCoverage,
    /// A count is representable on every supported target.
    PlatformStableCount,
    /// A checkpoint may truncate a deterministic run horizon.
    CheckpointTruncation,
}

/// Semantic role played by one authoring field in a cross-field constraint.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigConstraintOperandRole {
    /// Boolean or variant field that enables the constrained relationship.
    EnablingField,
    /// Value constrained as the smaller/minimum side of an ordering.
    Minimum,
    /// Value constrained as the larger/initial side of an ordering.
    Maximum,
    /// Capacity that must be positive for another field to be effective.
    Capacity,
    /// Trigger whose use depends on a capacity or horizon.
    Trigger,
    /// Retained-output bound covered by an attempt bound.
    RetainedOutput,
    /// Draft-attempt bound that must cover retained outputs.
    DraftAttempts,
    /// Deterministic run horizon.
    RunHorizon,
    /// Checkpoint that may truncate a run horizon.
    Checkpoint,
    /// Ordered schedule collection governed as a whole.
    Schedule,
}

/// Whether an operand template is included in the current schema projection.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigConstraintOperandScope {
    /// The operand path resolves to a field in this envelope.
    IncludedTemplate,
    /// A prefix filter intentionally omitted the operand template.
    ExternalTemplate,
}

/// One typed authoring path participating in a cross-field constraint.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct LnsConfigConstraintOperand {
    /// Typed path or dynamic-entry template governed by the rule.
    pub path: super::LnsConfigPath,
    /// Semantic role the path plays in the relationship.
    pub role: LnsConfigConstraintOperandRole,
    /// Whether the referenced template is included in this projection.
    pub scope: LnsConfigConstraintOperandScope,
}

impl LnsConfigConstraintOperand {
    /// Creates one typed operand descriptor.
    #[must_use]
    pub const fn new(path: super::LnsConfigPath, role: LnsConfigConstraintOperandRole) -> Self {
        Self {
            path,
            role,
            scope: LnsConfigConstraintOperandScope::IncludedTemplate,
        }
    }
}

/// Discoverable description of one shared validation rule.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct LnsConfigConstraintDescriptor {
    /// Stable rule identity.
    pub id: LnsConfigConstraintId,
    /// Machine-readable rule family.
    pub kind: LnsConfigConstraintKind,
    /// Human-readable generic explanation; policy must not match on this text.
    pub description: String,
    /// Typed paths and roles participating in a cross-field relationship.
    pub operands: Vec<LnsConfigConstraintOperand>,
}

impl LnsConfigConstraintDescriptor {
    /// Creates a typed rule descriptor.
    #[must_use]
    pub fn new(
        id: LnsConfigConstraintId,
        kind: LnsConfigConstraintKind,
        description: impl Into<String>,
    ) -> Self {
        Self {
            id,
            kind,
            description: description.into(),
            operands: Vec::new(),
        }
    }

    /// Attaches typed operands for a cross-field relationship.
    #[must_use]
    pub fn with_operands(
        mut self,
        operands: impl IntoIterator<Item = LnsConfigConstraintOperand>,
    ) -> Self {
        self.operands = operands.into_iter().collect();
        self
    }
}
