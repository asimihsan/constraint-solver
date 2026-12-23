// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Canonical static and resolved discovery envelopes.

#[path = "envelope/checked.rs"]
mod checked;
#[path = "envelope/occurrence.rs"]
mod occurrence;

pub use occurrence::ResolvedLnsConfigOccurrence;

use std::collections::BTreeSet;

use crate::sha256::hex_digest;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use checked::{
    ensure_consistent_occurrence, ensure_reciprocal_constraint_topology,
    ensure_supported_schema_version, ensure_unique_constraint_ids, ensure_unique_paths,
    is_lowercase_sha256,
};

use super::{
    LNS_CONFIG_DISCOVERY_SCHEMA_VERSION, LnsConfigActivationCondition,
    LnsConfigConstraintDescriptor, LnsConfigConstraintId, LnsConfigConstraintOperandScope,
    LnsConfigFieldSemantics, LnsConfigPath, LnsConfigSchemaKind, LnsConfigValue,
};

/// One statically discoverable authoring template.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsConfigFieldSchema {
    /// Canonical typed path to the field or dynamic-entry template.
    pub path: LnsConfigPath,
    /// Closed serialized value shape and legal scalar/variant bounds.
    pub schema_kind: LnsConfigSchemaKind,
    /// Generic documented default; absent when context owns the value.
    pub documented_default: Option<LnsConfigValue>,
    /// Typed work, comparison, reset, boundary, and disable semantics.
    pub semantics: LnsConfigFieldSemantics,
    /// Condition under which this template has a resolved occurrence.
    pub activation: LnsConfigActivationCondition,
    /// Stable shared constraints governing this field.
    pub constraint_ids: Vec<LnsConfigConstraintId>,
}

impl LnsConfigFieldSchema {
    /// Creates one field template. Envelope construction canonicalizes constraints.
    #[must_use]
    pub const fn new(
        path: LnsConfigPath,
        schema_kind: LnsConfigSchemaKind,
        semantics: LnsConfigFieldSemantics,
        activation: LnsConfigActivationCondition,
    ) -> Self {
        Self {
            path,
            schema_kind,
            documented_default: None,
            semantics,
            activation,
            constraint_ids: Vec::new(),
        }
    }

    /// Sets the generic documented default.
    #[must_use]
    pub fn with_documented_default(mut self, value: LnsConfigValue) -> Self {
        self.documented_default = Some(value);
        self
    }

    /// Sets shared constraint identities.
    #[must_use]
    pub fn with_constraint_ids(
        mut self,
        constraint_ids: impl IntoIterator<Item = LnsConfigConstraintId>,
    ) -> Self {
        self.constraint_ids = constraint_ids.into_iter().collect();
        self
    }
}

/// Invalid or noncanonical discovery-envelope construction.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum LnsConfigDiscoveryError {
    /// Two static or resolved records used one typed path.
    #[error("duplicate LNS config discovery path {path:?}")]
    DuplicatePath {
        /// Repeated typed path.
        path: LnsConfigPath,
    },
    /// Two rule descriptors used one stable identity.
    #[error("duplicate LNS config constraint ID {id}")]
    DuplicateConstraintId {
        /// Repeated stable rule identity.
        id: LnsConfigConstraintId,
    },
    /// A field referenced a rule not present in the schema envelope.
    #[error("unknown LNS config constraint ID {id}")]
    UnknownConstraintId {
        /// Missing stable rule identity.
        id: LnsConfigConstraintId,
    },
    /// A cross-field descriptor referenced no matching authoring template.
    #[error("unknown LNS config constraint operand path {path:?}")]
    UnknownConstraintOperandPath {
        /// Missing typed authoring path.
        path: LnsConfigPath,
    },
    /// The serialized envelope uses an unsupported discovery schema version.
    #[error("unsupported LNS config discovery schema version {actual}; expected {expected}")]
    UnsupportedSchemaVersion {
        /// Supported version compiled into this library.
        expected: u32,
        /// Version supplied by the serialized envelope.
        actual: u32,
    },
    /// Serialized records were not in their unique canonical order.
    #[error("LNS config discovery records must use canonical ordering and uniqueness")]
    NonCanonicalOrdering,
    /// A resolved occurrence's redundant default projection was inconsistent.
    #[error("inconsistent resolved LNS config occurrence at {path:?}")]
    InconsistentResolvedOccurrence {
        /// Path whose redundant fields disagree.
        path: LnsConfigPath,
    },
    /// The source config identity was not canonical lowercase SHA-256.
    #[error("source config SHA-256 must be 64 lowercase hexadecimal characters")]
    InvalidSourceConfigSha256,
    /// A serialized schema kind has impossible bounds or vocabulary.
    #[error("invalid LNS config schema kind at {path:?}")]
    InvalidSchemaKind {
        /// Field whose recursive kind is invalid.
        path: LnsConfigPath,
    },
    /// A documented default does not satisfy its declared schema kind.
    #[error("invalid LNS config documented default at {path:?}")]
    InvalidDocumentedDefault {
        /// Field whose default violates its kind.
        path: LnsConfigPath,
    },
    /// A relational constraint and participating field disagree.
    #[error("invalid LNS config constraint topology for {id} at {path:?}")]
    InvalidConstraintTopology {
        /// Relational rule identity.
        id: LnsConfigConstraintId,
        /// Field or operand path whose reciprocal join is missing.
        path: LnsConfigPath,
    },
    /// A serialized descriptor differs from the solver-owned rule registry.
    #[error("noncanonical LNS config constraint descriptor {id}")]
    NonCanonicalConstraintDescriptor {
        /// Mutated or unknown descriptor identity.
        id: LnsConfigConstraintId,
    },
    /// Canonical JSON serialization unexpectedly failed.
    #[error("canonical LNS config discovery serialization failed: {message}")]
    CanonicalSerialization {
        /// Serialization diagnostic.
        message: String,
    },
}

/// Versioned static authoring schema for canonical LNS configuration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedLnsConfigSchema")]
pub struct LnsConfigSchema {
    schema_version: u32,
    fields: Vec<LnsConfigFieldSchema>,
    constraints: Vec<LnsConfigConstraintDescriptor>,
}

#[derive(Deserialize)]
struct UncheckedLnsConfigSchema {
    schema_version: u32,
    fields: Vec<LnsConfigFieldSchema>,
    constraints: Vec<LnsConfigConstraintDescriptor>,
}

impl TryFrom<UncheckedLnsConfigSchema> for LnsConfigSchema {
    type Error = LnsConfigDiscoveryError;

    fn try_from(unchecked: UncheckedLnsConfigSchema) -> Result<Self, Self::Error> {
        ensure_supported_schema_version(unchecked.schema_version)?;
        let expected_fields = unchecked.fields.clone();
        let expected_constraints = unchecked.constraints.clone();
        let checked = Self::new(unchecked.fields, unchecked.constraints)?;
        if checked.fields != expected_fields || checked.constraints != expected_constraints {
            return Err(LnsConfigDiscoveryError::NonCanonicalOrdering);
        }
        checked.ensure_canonical_constraint_descriptors()?;
        Ok(checked)
    }
}

impl LnsConfigSchema {
    /// Constructs a canonical schema sorted by typed path and constraint ID.
    pub(crate) fn new(
        mut fields: Vec<LnsConfigFieldSchema>,
        mut constraints: Vec<LnsConfigConstraintDescriptor>,
    ) -> Result<Self, LnsConfigDiscoveryError> {
        fields.sort_by(|left, right| left.path.cmp(&right.path));
        constraints.sort_by(|left, right| left.id.cmp(&right.id));
        ensure_unique_paths(fields.iter().map(|field| &field.path))?;
        ensure_unique_constraint_ids(&constraints)?;
        for field in &fields {
            if !field.schema_kind.is_valid() {
                return Err(LnsConfigDiscoveryError::InvalidSchemaKind {
                    path: field.path.clone(),
                });
            }
            if field
                .documented_default
                .as_ref()
                .is_some_and(|default| !field.schema_kind.accepts(default))
            {
                return Err(LnsConfigDiscoveryError::InvalidDocumentedDefault {
                    path: field.path.clone(),
                });
            }
        }
        let field_paths = fields
            .iter()
            .map(|field| field.path.clone())
            .collect::<BTreeSet<_>>();
        for descriptor in &mut constraints {
            descriptor.operands.sort();
            descriptor.operands.dedup();
            for operand in &descriptor.operands {
                let included = field_paths.contains(&operand.path);
                if operand.scope == LnsConfigConstraintOperandScope::IncludedTemplate && !included {
                    return Err(LnsConfigDiscoveryError::UnknownConstraintOperandPath {
                        path: operand.path.clone(),
                    });
                }
                if operand.scope == LnsConfigConstraintOperandScope::ExternalTemplate && included {
                    return Err(LnsConfigDiscoveryError::NonCanonicalOrdering);
                }
            }
        }
        let known = constraints
            .iter()
            .map(|descriptor| descriptor.id.clone())
            .collect::<BTreeSet<_>>();
        for field in &mut fields {
            field.constraint_ids.sort();
            field.constraint_ids.dedup();
            for id in &field.constraint_ids {
                if !known.contains(id) {
                    return Err(LnsConfigDiscoveryError::UnknownConstraintId { id: id.clone() });
                }
            }
        }
        ensure_reciprocal_constraint_topology(&fields, &constraints)?;
        Ok(Self {
            schema_version: LNS_CONFIG_DISCOVERY_SCHEMA_VERSION,
            fields,
            constraints,
        })
    }

    fn ensure_canonical_constraint_descriptors(&self) -> Result<(), LnsConfigDiscoveryError> {
        checked::ensure_canonical_constraint_descriptors(&self.constraints)
    }

    /// Returns the discovery schema version.
    #[must_use]
    pub const fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Returns canonical field templates in typed path order.
    #[must_use]
    pub fn fields(&self) -> &[LnsConfigFieldSchema] {
        &self.fields
    }

    /// Returns shared rule descriptors in stable ID order.
    #[must_use]
    pub fn constraints(&self) -> &[LnsConfigConstraintDescriptor] {
        &self.constraints
    }

    /// Finds the static template governing an exact resolved occurrence path.
    ///
    /// Dynamic collection entries and score levels are normalized using their
    /// typed path variants; no serialized path text is split or interpreted.
    #[must_use]
    pub fn template_for_occurrence(
        &self,
        occurrence_path: &LnsConfigPath,
    ) -> Option<&LnsConfigFieldSchema> {
        let template_path = occurrence_path.template_path();
        let exact = self
            .fields
            .binary_search_by(|field| field.path.cmp(&template_path))
            .ok()
            .map(|index| &self.fields[index]);
        if exact.is_some() {
            return exact;
        }
        let super::LnsConfigPathSegment::CollectionEntry { .. } =
            occurrence_path.segments().last()?
        else {
            return None;
        };
        let collection_path = LnsConfigPath::new(
            occurrence_path.segments()[..occurrence_path.segments().len() - 1]
                .iter()
                .cloned(),
        );
        self.fields
            .binary_search_by(|field| field.path.cmp(&collection_path))
            .ok()
            .map(|index| &self.fields[index])
    }

    /// Returns deterministic compact JSON bytes.
    pub fn canonical_json(&self) -> Result<Vec<u8>, LnsConfigDiscoveryError> {
        canonical_json(self)
    }

    /// Returns lowercase SHA-256 identity over canonical JSON bytes.
    pub fn sha256_hex(&self) -> Result<String, LnsConfigDiscoveryError> {
        Ok(hex_digest(self.canonical_json()?))
    }

    /// Returns a schema containing only fields under `prefix`.
    #[must_use]
    pub fn filter_path_prefix(&self, prefix: &LnsConfigPath) -> Self {
        let start = self.fields.partition_point(|field| field.path < *prefix);
        let fields = self.fields[start..]
            .iter()
            .take_while(|field| field.path.starts_with(prefix))
            .cloned()
            .collect::<Vec<_>>();
        let used = fields
            .iter()
            .flat_map(|field| &field.constraint_ids)
            .collect::<BTreeSet<_>>();
        let field_paths = fields
            .iter()
            .map(|field| field.path.clone())
            .collect::<BTreeSet<_>>();
        let mut constraints = self
            .constraints
            .iter()
            .filter(|descriptor| used.contains(&descriptor.id))
            .cloned()
            .collect::<Vec<_>>();
        for descriptor in &mut constraints {
            for operand in &mut descriptor.operands {
                operand.scope = if field_paths.contains(&operand.path) {
                    LnsConfigConstraintOperandScope::IncludedTemplate
                } else {
                    LnsConfigConstraintOperandScope::ExternalTemplate
                };
            }
        }
        Self {
            schema_version: self.schema_version,
            fields,
            constraints,
        }
    }

    /// Prepends a downstream-owned typed root to every field path.
    #[must_use]
    pub fn with_path_prefix(&self, prefix: &LnsConfigPath) -> Self {
        let mut prefixed = self.clone();
        for field in &mut prefixed.fields {
            field.path = field.path.with_prefix(prefix);
            field.activation = field.activation.with_path_prefix(prefix);
        }
        for constraint in &mut prefixed.constraints {
            for operand in &mut constraint.operands {
                operand.path = operand.path.with_prefix(prefix);
            }
        }
        prefixed
    }
}

/// Versioned resolved occurrences bound to one exact validated source config.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedResolvedLnsConfigDiscovery")]
pub struct ResolvedLnsConfigDiscovery {
    schema_version: u32,
    source_config_sha256: String,
    occurrences: Vec<ResolvedLnsConfigOccurrence>,
}

#[derive(Deserialize)]
struct UncheckedResolvedLnsConfigDiscovery {
    schema_version: u32,
    source_config_sha256: String,
    occurrences: Vec<ResolvedLnsConfigOccurrence>,
}

impl TryFrom<UncheckedResolvedLnsConfigDiscovery> for ResolvedLnsConfigDiscovery {
    type Error = LnsConfigDiscoveryError;

    fn try_from(unchecked: UncheckedResolvedLnsConfigDiscovery) -> Result<Self, Self::Error> {
        ensure_supported_schema_version(unchecked.schema_version)?;
        let expected_occurrences = unchecked.occurrences.clone();
        let checked = Self::new(unchecked.source_config_sha256, unchecked.occurrences)?;
        if checked.occurrences != expected_occurrences {
            return Err(LnsConfigDiscoveryError::NonCanonicalOrdering);
        }
        Ok(checked)
    }
}

impl ResolvedLnsConfigDiscovery {
    /// Constructs canonical resolved discovery sorted by typed occurrence path.
    pub fn new(
        source_config_sha256: impl Into<String>,
        mut occurrences: Vec<ResolvedLnsConfigOccurrence>,
    ) -> Result<Self, LnsConfigDiscoveryError> {
        let source_digest = source_config_sha256.into();
        if !is_lowercase_sha256(&source_digest) {
            return Err(LnsConfigDiscoveryError::InvalidSourceConfigSha256);
        }
        occurrences.sort_by(|left, right| left.path().cmp(right.path()));
        ensure_unique_paths(occurrences.iter().map(ResolvedLnsConfigOccurrence::path))?;
        for occurrence in &occurrences {
            ensure_consistent_occurrence(occurrence)?;
        }
        Ok(Self {
            schema_version: LNS_CONFIG_DISCOVERY_SCHEMA_VERSION,
            source_config_sha256: source_digest,
            occurrences,
        })
    }

    /// Returns the discovery schema version.
    #[must_use]
    pub const fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Returns the exact canonical source-config SHA-256.
    #[must_use]
    pub fn source_config_sha256(&self) -> &str {
        &self.source_config_sha256
    }

    /// Returns resolved occurrences in typed path order.
    #[must_use]
    pub fn occurrences(&self) -> &[ResolvedLnsConfigOccurrence] {
        &self.occurrences
    }

    /// Returns deterministic compact JSON bytes.
    pub fn canonical_json(&self) -> Result<Vec<u8>, LnsConfigDiscoveryError> {
        canonical_json(self)
    }

    /// Returns lowercase SHA-256 identity over canonical JSON bytes.
    pub fn sha256_hex(&self) -> Result<String, LnsConfigDiscoveryError> {
        Ok(hex_digest(self.canonical_json()?))
    }

    /// Returns resolved occurrences under `prefix`, retaining their full paths.
    #[must_use]
    pub fn filter_path_prefix(&self, prefix: &LnsConfigPath) -> Self {
        let start = self
            .occurrences
            .partition_point(|occurrence| occurrence.path() < prefix);
        Self {
            schema_version: self.schema_version,
            source_config_sha256: self.source_config_sha256.clone(),
            occurrences: self.occurrences[start..]
                .iter()
                .take_while(|occurrence| occurrence.path().starts_with(prefix))
                .cloned()
                .collect(),
        }
    }

    /// Prepends a downstream-owned typed root to every occurrence path.
    #[must_use]
    pub fn with_path_prefix(&self, prefix: &LnsConfigPath) -> Self {
        let mut prefixed = self.clone();
        for occurrence in &mut prefixed.occurrences {
            occurrence.prefix_path(prefix);
        }
        prefixed
    }
}

fn canonical_json<T: Serialize>(value: &T) -> Result<Vec<u8>, LnsConfigDiscoveryError> {
    serde_json::to_vec(value).map_err(|error| LnsConfigDiscoveryError::CanonicalSerialization {
        message: error.to_string(),
    })
}
