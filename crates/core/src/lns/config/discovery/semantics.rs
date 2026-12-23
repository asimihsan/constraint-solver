// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Typed activation, comparison, applicability, and runtime semantics.

use serde::{Deserialize, Serialize};

use super::{LnsConfigPath, LnsConfigValue};
use crate::{LnsConfigResetScope, LnsConfigUnit};

/// Event counted by a numeric work or retention limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigCountedEvent {
    /// Completed LNS iteration attempts.
    CompletedIteration,
    /// Additional non-singleton sequence probes in one exploration phase.
    ExplorationProbe,
    /// Generated or evaluated proposal candidates.
    Proposal,
    /// Selected and applied trajectory steps.
    AppliedStep,
    /// Named operator draft attempts.
    DraftAttempt,
    /// Retained outputs or evidence records.
    RetainedRecord,
    /// Wall-clock milliseconds in an explicitly nondeterministic preview.
    WallClockMillisecond,
}

/// Meaning of a configured zero value.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigZeroSemantics {
    /// Zero is an ordinary enabled value.
    Value,
    /// Zero disables the behavior.
    Disables,
    /// Zero is rejected by validation.
    Invalid,
}

/// Score or policy comparator used by a configurable decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigComparator {
    /// No comparison is performed.
    None,
    /// Lexicographic score comparison.
    LexicographicScore,
    /// Exact scalar comparison.
    Scalar,
    /// Componentwise deterioration comparison.
    ComponentwiseDeterioration,
}

/// Named state or threshold against which a comparison is made.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigComparisonReference {
    /// No reference applies.
    None,
    /// Current trajectory/reference solution.
    Current,
    /// Seed of the current phase.
    PhaseSeed,
    /// Original state at run start.
    RunStart,
    /// Best promotion-eligible state seen so far.
    BestSoFar,
    /// Configured score or scalar threshold.
    ConfiguredThreshold,
}

/// Static condition under which a field template is active.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum LnsConfigActivationCondition {
    /// The field is always part of the active configuration shape.
    Always,
    /// The field is active when a path selects the named variant.
    VariantSelected {
        /// Variant-owning path.
        path: LnsConfigPath,
        /// Required serialized variant spelling.
        variant: String,
    },
    /// The field is active when the optional value at a path is present.
    OptionalPresent {
        /// Optional-owning path.
        path: LnsConfigPath,
    },
    /// The template applies to configured entries of an ordered collection.
    CollectionEntryPresent {
        /// Collection-owning path.
        path: LnsConfigPath,
    },
    /// Every nested condition must be true.
    All {
        /// Ordered activation conditions.
        conditions: Vec<Self>,
    },
}

impl LnsConfigActivationCondition {
    /// Prepends a typed root to every path referenced by this condition.
    #[must_use]
    pub(crate) fn with_path_prefix(&self, prefix: &LnsConfigPath) -> Self {
        match self {
            Self::Always => Self::Always,
            Self::VariantSelected { path, variant } => Self::VariantSelected {
                path: path.with_prefix(prefix),
                variant: variant.clone(),
            },
            Self::OptionalPresent { path } => Self::OptionalPresent {
                path: path.with_prefix(prefix),
            },
            Self::CollectionEntryPresent { path } => Self::CollectionEntryPresent {
                path: path.with_prefix(prefix),
            },
            Self::All { conditions } => Self::All {
                conditions: conditions
                    .iter()
                    .map(|condition| condition.with_path_prefix(prefix))
                    .collect(),
            },
        }
    }
}

/// Static semantics attached to one authoring template.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsConfigFieldSemantics {
    /// Numeric unit when the value represents a quantity.
    pub unit: Option<LnsConfigUnit>,
    /// Exact event counted by a work limit, if any.
    pub counted_event: Option<LnsConfigCountedEvent>,
    /// Scope at which a counter resets, if any.
    pub reset_scope: Option<LnsConfigResetScope>,
    /// Whether a declared boundary includes its endpoint.
    pub inclusive: bool,
    /// Meaning of zero for numeric values.
    pub zero: LnsConfigZeroSemantics,
    /// Comparator used by the policy.
    pub comparator: LnsConfigComparator,
    /// Named reference used by that comparator.
    pub comparison_reference: LnsConfigComparisonReference,
}

/// Whether a configured occurrence contributes to active behavior.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigApplicability {
    /// The configured value is active.
    Applicable,
    /// The configured value explicitly disables its behavior.
    Disabled,
}

/// Runtime fact required before a configured value can be fully resolved.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigRuntimeContext {
    /// Number of currently eligible operator actions.
    EligibleActionCount,
    /// Exact problem-owned multi-level score schema.
    ScoreSchema,
    /// Capabilities of the selected runtime backend.
    BackendCapabilities,
}

/// Resolution status of a value after static config validation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "status")]
pub enum LnsConfigRuntimeResolution {
    /// Configuration alone determines the effective value.
    ConfigResolved {
        /// Effective config-resolved value.
        value: LnsConfigValue,
    },
    /// Runtime context is required before an effective value exists.
    RequiresContext {
        /// Closed runtime fact still required.
        context: LnsConfigRuntimeContext,
    },
}
