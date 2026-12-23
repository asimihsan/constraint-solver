// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Typed paths for static templates and resolved configuration occurrences.

use serde::{Deserialize, Serialize};

use crate::ScoreLevelId;

/// One unambiguous segment in the canonical serialized config hierarchy.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum LnsConfigPathSegment {
    /// A serialized struct field.
    Field {
        /// Exact serialized field name.
        name: String,
    },
    /// An active or template enum variant.
    Variant {
        /// Exact serialized variant name.
        name: String,
    },
    /// One ordered collection entry, preserving index and stable identity.
    CollectionEntry {
        /// Numeric configured position; ordering is numeric, not textual.
        index: u64,
        /// Stable entry identity, retained as a value rather than dotted path text.
        stable_id: String,
    },
    /// Static template for every entry in an ordered collection.
    CollectionEntryTemplate,
    /// One named score-schema level.
    ScoreLevel {
        /// Numeric score-schema position; ordering follows schema priority.
        index: u64,
        /// Exact stable score-level identity.
        name: ScoreLevelId,
    },
    /// Static template for every configured score-schema level.
    ScoreLevelTemplate,
}

impl LnsConfigPathSegment {
    /// Creates a field segment.
    #[must_use]
    pub fn field(name: impl Into<String>) -> Self {
        Self::Field { name: name.into() }
    }

    /// Creates a variant segment.
    #[must_use]
    pub fn variant(name: impl Into<String>) -> Self {
        Self::Variant { name: name.into() }
    }

    /// Creates an ordered collection-entry segment.
    #[must_use]
    pub fn collection_entry(index: u64, stable_id: impl Into<String>) -> Self {
        Self::CollectionEntry {
            index,
            stable_id: stable_id.into(),
        }
    }

    /// Creates a static collection-entry template segment.
    #[must_use]
    pub const fn collection_entry_template() -> Self {
        Self::CollectionEntryTemplate
    }

    /// Creates a score-level segment.
    #[must_use]
    pub fn score_level(index: u64, name: impl Into<ScoreLevelId>) -> Self {
        Self::ScoreLevel {
            index,
            name: name.into(),
        }
    }

    /// Creates a static score-level template segment.
    #[must_use]
    pub const fn score_level_template() -> Self {
        Self::ScoreLevelTemplate
    }
}

/// Ordered typed path that never requires splitting or escaping dotted text.
#[derive(Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LnsConfigPath(Vec<LnsConfigPathSegment>);

impl LnsConfigPath {
    /// Creates a path from ordered typed segments.
    #[must_use]
    pub fn new(segments: impl IntoIterator<Item = LnsConfigPathSegment>) -> Self {
        Self(segments.into_iter().collect())
    }

    /// Returns the ordered path segments.
    #[must_use]
    pub fn segments(&self) -> &[LnsConfigPathSegment] {
        &self.0
    }

    /// Returns whether this path begins with all segments in `prefix`.
    #[must_use]
    pub fn starts_with(&self, prefix: &Self) -> bool {
        self.0.starts_with(&prefix.0)
    }

    /// Returns this path with `prefix` prepended.
    #[must_use]
    pub fn with_prefix(&self, prefix: &Self) -> Self {
        Self(prefix.0.iter().chain(&self.0).cloned().collect())
    }

    /// Removes `prefix` without parsing or interpreting stable ID values.
    #[must_use]
    pub fn strip_prefix(&self, prefix: &Self) -> Option<Self> {
        self.0
            .strip_prefix(prefix.0.as_slice())
            .map(|segments| Self(segments.to_vec()))
    }

    /// Returns the static template path matching this exact occurrence path.
    ///
    /// Ordered collection entries and score levels are replaced by their typed
    /// template segments. Direct static paths are returned unchanged.
    #[must_use]
    pub fn template_path(&self) -> Self {
        Self(
            self.0
                .iter()
                .map(|path_segment| match path_segment {
                    LnsConfigPathSegment::CollectionEntry { .. } => {
                        LnsConfigPathSegment::CollectionEntryTemplate
                    }
                    LnsConfigPathSegment::ScoreLevel { .. } => {
                        LnsConfigPathSegment::ScoreLevelTemplate
                    }
                    unchanged @ (LnsConfigPathSegment::Field { .. }
                    | LnsConfigPathSegment::Variant { .. }
                    | LnsConfigPathSegment::CollectionEntryTemplate
                    | LnsConfigPathSegment::ScoreLevelTemplate) => unchanged.clone(),
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{LnsConfigPath, LnsConfigPathSegment as Segment};
    use crate::{
        LnsConfigActivationCondition as Activation, LnsConfigApplicability, LnsConfigComparator,
        LnsConfigComparisonReference, LnsConfigFieldSchema, LnsConfigFieldSemantics,
        LnsConfigRuntimeResolution, LnsConfigSchema, LnsConfigSchemaKind, LnsConfigValue,
        LnsConfigZeroSemantics, LnsSearchConfig, ResolvedLnsConfigDiscovery,
        ResolvedLnsConfigOccurrence,
    };

    fn path(name: &str) -> LnsConfigPath {
        LnsConfigPath::new([Segment::field(name)])
    }

    fn field(path: LnsConfigPath, activation: Activation) -> LnsConfigFieldSchema {
        LnsConfigFieldSchema::new(
            path,
            LnsConfigSchemaKind::Boolean,
            LnsConfigFieldSemantics {
                unit: None,
                counted_event: None,
                reset_scope: None,
                inclusive: false,
                zero: LnsConfigZeroSemantics::Value,
                comparator: LnsConfigComparator::None,
                comparison_reference: LnsConfigComparisonReference::None,
            },
            activation,
        )
    }

    fn occurrence(name: &str, differs: bool) -> ResolvedLnsConfigOccurrence {
        ResolvedLnsConfigOccurrence::new(
            path(name),
            LnsConfigValue::Boolean(true),
            differs,
            LnsConfigApplicability::Applicable,
            LnsConfigRuntimeResolution::ConfigResolved {
                value: LnsConfigValue::Boolean(true),
            },
        )
    }

    #[test]
    fn template_lookup_normalizes_dynamic_segments_and_preserves_direct_paths() {
        let direct = path("direct");
        let collection_template = LnsConfigPath::new([
            Segment::field("operators"),
            Segment::collection_entry_template(),
            Segment::field("weight"),
        ]);
        let score_template = LnsConfigPath::new([
            Segment::field("thresholds"),
            Segment::score_level_template(),
        ]);
        let schema = LnsConfigSchema::new(
            vec![
                field(direct.clone(), Activation::Always),
                field(collection_template.clone(), Activation::Always),
                field(score_template.clone(), Activation::Always),
            ],
            vec![],
        )
        .expect("test schema should be valid");

        assert_eq!(
            schema
                .template_for_occurrence(&direct)
                .map(|field| &field.path),
            Some(&direct)
        );
        let collection_occurrence = LnsConfigPath::new([
            Segment::field("operators"),
            Segment::collection_entry(7, "stable.id.with.dots"),
            Segment::field("weight"),
        ]);
        assert_eq!(
            schema
                .template_for_occurrence(&collection_occurrence)
                .map(|field| &field.path),
            Some(&collection_template)
        );
        let score_occurrence = LnsConfigPath::new([
            Segment::field("thresholds"),
            Segment::score_level(2, "soft-cost"),
        ]);
        assert_eq!(
            schema
                .template_for_occurrence(&score_occurrence)
                .map(|field| &field.path),
            Some(&score_template)
        );
    }

    #[test]
    fn schema_deserialization_rejects_versions_order_and_unknown_constraints() {
        let schema = LnsSearchConfig::discovery_schema().expect("canonical schema should build");
        let canonical: Value = serde_json::to_value(&schema).expect("schema should serialize");
        assert_eq!(
            serde_json::from_value::<LnsConfigSchema>(canonical.clone())
                .expect("canonical schema should deserialize"),
            schema
        );

        let mut wrong_version = canonical.clone();
        wrong_version["schema_version"] = Value::from(99_u32);
        serde_json::from_value::<LnsConfigSchema>(wrong_version).unwrap_err();

        let mut wrong_order = canonical.clone();
        wrong_order["fields"]
            .as_array_mut()
            .expect("fields should be an array")
            .reverse();
        serde_json::from_value::<LnsConfigSchema>(wrong_order).unwrap_err();

        let mut unknown_constraint = canonical;
        unknown_constraint["fields"][0]["constraint_ids"] =
            Value::Array(vec![Value::from("unknown")]);
        serde_json::from_value::<LnsConfigSchema>(unknown_constraint).unwrap_err();
    }

    #[test]
    fn resolved_deserialization_rejects_noncanonical_or_inconsistent_data() {
        let discovery = ResolvedLnsConfigDiscovery::new(
            "0".repeat(64),
            vec![occurrence("a", true), occurrence("b", false)],
        )
        .expect("test discovery should be valid");
        let canonical: Value =
            serde_json::to_value(&discovery).expect("discovery should serialize");
        assert_eq!(
            serde_json::from_value::<ResolvedLnsConfigDiscovery>(canonical.clone())
                .expect("canonical resolved discovery should deserialize"),
            discovery
        );

        let mut wrong_order = canonical.clone();
        wrong_order["occurrences"]
            .as_array_mut()
            .expect("occurrences should be an array")
            .reverse();
        serde_json::from_value::<ResolvedLnsConfigDiscovery>(wrong_order).unwrap_err();

        let mut inconsistent = canonical.clone();
        inconsistent["occurrences"][0]["non_default_configured_value"] = Value::Null;
        serde_json::from_value::<ResolvedLnsConfigDiscovery>(inconsistent).unwrap_err();

        let mut invalid_digest = canonical;
        invalid_digest["source_config_sha256"] = Value::from("A".repeat(64));
        serde_json::from_value::<ResolvedLnsConfigDiscovery>(invalid_digest).unwrap_err();
    }

    #[test]
    fn prefixing_recursively_updates_activation_paths() {
        let nested = field(
            path("leaf"),
            Activation::All {
                conditions: vec![
                    Activation::VariantSelected {
                        path: path("strategy"),
                        variant: "threshold".to_owned(),
                    },
                    Activation::All {
                        conditions: vec![Activation::OptionalPresent {
                            path: path("limit"),
                        }],
                    },
                ],
            },
        );
        let schema = LnsConfigSchema::new(vec![nested], vec![])
            .expect("test schema should be valid")
            .with_path_prefix(&path("repair"));
        let serialized = serde_json::to_string(&schema).expect("schema should serialize");

        assert_eq!(serialized.matches("repair").count(), 3);
    }
}
