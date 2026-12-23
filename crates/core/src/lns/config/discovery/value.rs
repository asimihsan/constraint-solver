// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Closed schema and value vocabulary for configuration discovery.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::ScoreLevelId;

/// Stable identity for a structured serialized value owned by another contract.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LnsConfigStructuredTypeId(String);

impl LnsConfigStructuredTypeId {
    /// Creates a structured type identity.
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

/// Closed authoring shape of one configurable value.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum LnsConfigSchemaKind {
    /// Unsigned integer with optional inclusive legal limits.
    UnsignedScalar {
        /// Inclusive legal minimum when bounded.
        inclusive_minimum: Option<u64>,
        /// Inclusive legal maximum when bounded.
        inclusive_maximum: Option<u64>,
    },
    /// Signed integer with optional inclusive legal limits.
    SignedScalar {
        /// Inclusive legal minimum when bounded.
        inclusive_minimum: Option<i64>,
        /// Inclusive legal maximum when bounded.
        inclusive_maximum: Option<i64>,
    },
    /// Boolean flag.
    Boolean,
    /// Closed serialized variant vocabulary.
    ClosedVariant {
        /// Allowed serialized variant spellings in canonical order.
        allowed_values: Vec<String>,
    },
    /// Optional value with a typed inner shape.
    Optional {
        /// Shape used when a value is present.
        value_kind: Box<Self>,
    },
    /// Structured value governed by the named external type contract.
    TypedStructured {
        /// Stable external type identity.
        type_id: LnsConfigStructuredTypeId,
    },
    /// Ordered homogeneous collection.
    OrderedCollection {
        /// Shape of each entry.
        entry_kind: Box<Self>,
    },
    /// Ordered entries keyed by score-level identity.
    ScoreLevelMap {
        /// Shape of each score-level value.
        value_kind: Box<Self>,
    },
    /// Ordered schedule entry keyed by a stable ID.
    StableIdScheduleEntry {
        /// Shape of the entry payload after its stable ID.
        value_kind: Box<Self>,
    },
}

/// One score-level value preserving exact configured order and identity.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsConfigScoreLevelValue {
    /// Stable score-level identity.
    pub level: ScoreLevelId,
    /// Value configured for this level.
    pub value: LnsConfigValue,
}

/// Closed serialized value vocabulary for defaults and resolved occurrences.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "value")]
pub enum LnsConfigValue {
    /// Unsigned integer.
    UnsignedScalar(u64),
    /// Signed integer.
    SignedScalar(i64),
    /// Boolean flag.
    Boolean(bool),
    /// One closed serialized variant spelling.
    ClosedVariant(String),
    /// Optional typed value.
    Optional(Option<Box<Self>>),
    /// Structured JSON governed by an external typed contract.
    TypedStructured {
        /// Stable external type identity.
        type_id: LnsConfigStructuredTypeId,
        /// Canonical serialized representation of the typed value.
        value: serde_json::Value,
    },
    /// Ordered homogeneous values.
    OrderedCollection(Vec<Self>),
    /// Ordered score-level entries.
    ScoreLevelMap(Vec<LnsConfigScoreLevelValue>),
    /// One stable-ID schedule entry and its typed payload.
    StableIdScheduleEntry {
        /// Stable registry join key.
        stable_id: String,
        /// Typed entry payload.
        value: Box<Self>,
    },
}

impl LnsConfigSchemaKind {
    pub(crate) fn is_valid(&self) -> bool {
        match self {
            Self::UnsignedScalar {
                inclusive_minimum,
                inclusive_maximum,
            } => ordered_bounds(*inclusive_minimum, *inclusive_maximum),
            Self::SignedScalar {
                inclusive_minimum,
                inclusive_maximum,
            } => ordered_bounds(*inclusive_minimum, *inclusive_maximum),
            Self::Boolean => true,
            Self::ClosedVariant { allowed_values } => {
                !allowed_values.is_empty()
                    && allowed_values.iter().all(|value| !value.is_empty())
                    && allowed_values.iter().collect::<BTreeSet<_>>().len() == allowed_values.len()
            }
            Self::Optional { value_kind }
            | Self::OrderedCollection {
                entry_kind: value_kind,
            }
            | Self::ScoreLevelMap { value_kind }
            | Self::StableIdScheduleEntry { value_kind } => value_kind.is_valid(),
            Self::TypedStructured { type_id } => !type_id.as_str().is_empty(),
        }
    }

    pub(crate) fn accepts(&self, value: &LnsConfigValue) -> bool {
        match (self, value) {
            (
                Self::UnsignedScalar {
                    inclusive_minimum,
                    inclusive_maximum,
                },
                LnsConfigValue::UnsignedScalar(actual),
            ) => within_bounds(*actual, *inclusive_minimum, *inclusive_maximum),
            (
                Self::SignedScalar {
                    inclusive_minimum,
                    inclusive_maximum,
                },
                LnsConfigValue::SignedScalar(actual),
            ) => within_bounds(*actual, *inclusive_minimum, *inclusive_maximum),
            (Self::Boolean, LnsConfigValue::Boolean(_))
            | (Self::Optional { .. }, LnsConfigValue::Optional(None)) => true,
            (Self::ClosedVariant { allowed_values }, LnsConfigValue::ClosedVariant(actual)) => {
                allowed_values.contains(actual)
            }
            (Self::Optional { value_kind }, LnsConfigValue::Optional(Some(actual))) => {
                value_kind.accepts(actual)
            }
            (
                Self::TypedStructured { type_id },
                LnsConfigValue::TypedStructured {
                    type_id: actual, ..
                },
            ) => type_id == actual,
            (Self::OrderedCollection { entry_kind }, LnsConfigValue::OrderedCollection(values)) => {
                values.iter().all(|entry| entry_kind.accepts(entry))
            }
            (Self::ScoreLevelMap { value_kind }, LnsConfigValue::ScoreLevelMap(values)) => {
                values.iter().all(|entry| value_kind.accepts(&entry.value))
                    && values
                        .iter()
                        .map(|entry| &entry.level)
                        .collect::<BTreeSet<_>>()
                        .len()
                        == values.len()
            }
            (
                Self::StableIdScheduleEntry { value_kind },
                LnsConfigValue::StableIdScheduleEntry {
                    stable_id,
                    value: entry_value,
                },
            ) => !stable_id.is_empty() && value_kind.accepts(entry_value),
            _ => false,
        }
    }
}

fn ordered_bounds<T: Ord>(minimum: Option<T>, maximum: Option<T>) -> bool {
    minimum
        .zip(maximum)
        .is_none_or(|(lower, upper)| lower <= upper)
}

fn within_bounds<T: Ord>(actual: T, minimum: Option<T>, maximum: Option<T>) -> bool {
    minimum.is_none_or(|lower| actual >= lower) && maximum.is_none_or(|upper| actual <= upper)
}
