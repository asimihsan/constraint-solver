// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Serde-driven structural oracle independent from discovery projection code.

#![expect(
    clippy::expect_used,
    clippy::panic,
    clippy::redundant_pub_crate,
    reason = "contract oracle fails at malformed fixture structure"
)]

use std::collections::BTreeMap;

use constraint_solver_core::{
    LnsConfigPath, LnsConfigPathSegment as Segment, LnsConfigSchemaKind, LnsConfigValue,
    LnsSearchConfig, OperatorSelectionPolicy,
};
use serde_json::{Map, Value};

pub(super) fn serialized_leaf_values(config: &LnsSearchConfig) -> BTreeMap<LnsConfigPath, Value> {
    let value = serde_json::to_value(config).expect("config serializes");
    let Value::Object(root) = value else {
        panic!("config must serialize as an object");
    };
    let mut values = BTreeMap::new();
    walk_object(config, &root, &[], &mut values);
    values
}

/// Looks up one canonical default POD leaf without consulting discovery metadata.
///
/// The leaf oracle normalizes externally tagged enum owners to their variant
/// label. This fallback also returns explicit `null` and empty-container values,
/// which resolved discovery intentionally omits when no occurrence is active.
pub(super) fn canonical_default_serialized_leaf(path: &LnsConfigPath) -> Option<Value> {
    let defaults =
        selection_variant_defaults(path).unwrap_or_else(|| LnsSearchConfig::synthetic(0, 0));
    if let Some(value) = serialized_leaf_values(&defaults).get(path) {
        return Some(value.clone());
    }
    let serialized = serde_json::to_value(defaults).expect("canonical defaults serialize");
    lookup_serialized_path(&serialized, path.segments()).cloned()
}

/// Activates the operator-selection variant named in `path` so variant-gated
/// documented defaults stay resolvable when they differ from the default policy.
fn selection_variant_defaults(path: &LnsConfigPath) -> Option<LnsSearchConfig> {
    let [
        Segment::Field { name: neighborhood },
        Segment::Field { name: selection },
        Segment::Variant { name: variant },
        ..,
    ] = path.segments()
    else {
        return None;
    };
    if neighborhood != "neighborhood" || selection != "operator_selection" {
        return None;
    }
    let policy = match variant.as_str() {
        "segmented-roulette" => OperatorSelectionPolicy::SegmentedRoulette {
            config: constraint_solver_core::SegmentedRouletteConfig::robust_default(),
        },
        "ucb" => OperatorSelectionPolicy::Ucb {
            config: constraint_solver_core::UcbConfig::robust_default(),
        },
        "dirichlet-ts" => OperatorSelectionPolicy::DirichletTs {
            config: constraint_solver_core::DirichletTsConfig::robust_default(),
        },
        _ => return None,
    };
    let mut defaults = LnsSearchConfig::synthetic(0, 0);
    defaults.neighborhood.operator_selection = policy;
    Some(defaults)
}

/// Independently checks that a discovery value has the schema's declared shape.
pub(super) fn value_conforms_to_kind(
    discovery_value: &LnsConfigValue,
    kind: &LnsConfigSchemaKind,
) -> bool {
    match (discovery_value, kind) {
        (
            LnsConfigValue::UnsignedScalar(scalar),
            LnsConfigSchemaKind::UnsignedScalar {
                inclusive_minimum,
                inclusive_maximum,
            },
        ) => bound_contains(*scalar, *inclusive_minimum, *inclusive_maximum),
        (
            LnsConfigValue::SignedScalar(scalar),
            LnsConfigSchemaKind::SignedScalar {
                inclusive_minimum,
                inclusive_maximum,
            },
        ) => bound_contains(*scalar, *inclusive_minimum, *inclusive_maximum),
        (LnsConfigValue::Boolean(_), LnsConfigSchemaKind::Boolean)
        | (LnsConfigValue::Optional(None), LnsConfigSchemaKind::Optional { .. }) => true,
        (
            LnsConfigValue::ClosedVariant(label),
            LnsConfigSchemaKind::ClosedVariant { allowed_values },
        ) => allowed_values.contains(label),
        (LnsConfigValue::Optional(Some(inner)), LnsConfigSchemaKind::Optional { value_kind }) => {
            value_conforms_to_kind(inner, value_kind)
        }
        (
            LnsConfigValue::TypedStructured { type_id, .. },
            LnsConfigSchemaKind::TypedStructured { type_id: expected },
        ) => type_id == expected,
        (
            LnsConfigValue::OrderedCollection(values),
            LnsConfigSchemaKind::OrderedCollection { entry_kind },
        ) => values
            .iter()
            .all(|entry| value_conforms_to_kind(entry, entry_kind)),
        (
            LnsConfigValue::ScoreLevelMap(values),
            LnsConfigSchemaKind::ScoreLevelMap { value_kind },
        ) => values
            .iter()
            .all(|entry| value_conforms_to_kind(&entry.value, value_kind)),
        (
            LnsConfigValue::StableIdScheduleEntry { value: inner, .. },
            LnsConfigSchemaKind::StableIdScheduleEntry { value_kind },
        ) => value_conforms_to_kind(inner, value_kind),
        _ => false,
    }
}

/// Converts one discovery value to the canonical serialized leaf it describes.
pub(super) fn discovery_value_as_json(discovery_value: &LnsConfigValue) -> Value {
    match discovery_value {
        LnsConfigValue::UnsignedScalar(scalar) => Value::from(*scalar),
        LnsConfigValue::SignedScalar(scalar) => Value::from(*scalar),
        LnsConfigValue::Boolean(flag) => Value::from(*flag),
        LnsConfigValue::ClosedVariant(label) => Value::from(label.clone()),
        LnsConfigValue::Optional(optional) => optional
            .as_deref()
            .map_or(Value::Null, discovery_value_as_json),
        LnsConfigValue::TypedStructured { value: json, .. } => json.clone(),
        LnsConfigValue::OrderedCollection(values) => {
            Value::Array(values.iter().map(discovery_value_as_json).collect())
        }
        LnsConfigValue::ScoreLevelMap(values) => Value::Array(
            values
                .iter()
                .map(|entry| discovery_value_as_json(&entry.value))
                .collect(),
        ),
        LnsConfigValue::StableIdScheduleEntry { value: inner, .. } => {
            discovery_value_as_json(inner)
        }
    }
}

fn bound_contains<T: Ord>(value: T, minimum: Option<T>, maximum: Option<T>) -> bool {
    minimum.is_none_or(|lower| value >= lower) && maximum.is_none_or(|upper| value <= upper)
}

fn lookup_serialized_path<'value>(
    mut value: &'value Value,
    segments: &[Segment],
) -> Option<&'value Value> {
    for segment in segments {
        value = match segment {
            Segment::Field { name } | Segment::Variant { name } => value.as_object()?.get(name)?,
            Segment::CollectionEntry { index, .. } | Segment::ScoreLevel { index, .. } => {
                value.as_array()?.get(usize::try_from(*index).ok()?)?
            }
            Segment::CollectionEntryTemplate | Segment::ScoreLevelTemplate => return None,
        };
    }
    Some(value)
}

fn walk_object(
    config: &LnsSearchConfig,
    object: &Map<String, Value>,
    prefix: &[Segment],
    paths: &mut BTreeMap<LnsConfigPath, Value>,
) {
    for (name, value) in object {
        let mut path = prefix.to_vec();
        path.push(Segment::field(name));
        match field_names(&path).as_slice() {
            ["neighborhood", "operator_selection"]
            | ["trajectory", "acceptance"]
            | ["termination", "limit"] => walk_enum(value, &path, paths),
            ["neighborhood", "phase_exploration", "acceptance_thresholds"] => {
                walk_thresholds(config, &path, paths);
            }
            ["memory", "initial_tabu_keys"] => walk_structured_collection(value, &path, paths),
            ["pre_lns_operators" | "proposal_refiners", "entries"] => {
                walk_schedule(value, &path, paths);
            }
            ["termination", "target_score"] => push_present(value, path, paths),
            _ => walk_value(config, value, path, paths),
        }
    }
}

fn walk_value(
    config: &LnsSearchConfig,
    value: &Value,
    path: Vec<Segment>,
    paths: &mut BTreeMap<LnsConfigPath, Value>,
) {
    match value {
        Value::Null => {}
        Value::Object(object) => walk_object(config, object, &path, paths),
        Value::Array(values) => {
            for (index, element) in values.iter().enumerate() {
                let mut indexed = path.clone();
                indexed.push(Segment::collection_entry(
                    u64::try_from(index).expect("fixture index fits u64"),
                    index.to_string(),
                ));
                walk_value(config, element, indexed, paths);
            }
        }
        Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            paths.insert(LnsConfigPath::new(path), value.clone());
        }
    }
}

fn walk_enum(value: &Value, owner: &[Segment], paths: &mut BTreeMap<LnsConfigPath, Value>) {
    if let Value::String(variant) = value {
        paths.insert(
            LnsConfigPath::new(owner.to_vec()),
            Value::String(variant.clone()),
        );
        return;
    }
    let Value::Object(variants) = value else {
        panic!("config enum must serialize as a string or object");
    };
    assert_eq!(variants.len(), 1, "externally tagged enum has one variant");
    let (variant, payload) = variants.iter().next().expect("one variant");
    paths.insert(
        LnsConfigPath::new(owner.to_vec()),
        Value::String(variant.clone()),
    );
    let mut variant_path = owner.to_vec();
    variant_path.push(Segment::variant(variant));
    match payload {
        Value::Object(fields) => walk_enum_payload(fields, variant_path, paths),
        Value::Null => {}
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            panic!("config enum payload must be object or null");
        }
    }
}

fn walk_enum_payload(
    fields: &Map<String, Value>,
    prefix: Vec<Segment>,
    paths: &mut BTreeMap<LnsConfigPath, Value>,
) {
    for (name, value) in fields {
        let mut path = prefix.clone();
        path.push(Segment::field(name));
        match value {
            // `class_priors` is one leaf governed by `dirichlet-prior-table/v1`:
            // a per-family table that discovery publishes as a single typed
            // structured occurrence. The oracle must stop here rather than walk
            // into `default`/`by_family` and invent leaves discovery never
            // publishes -- and rather than treat it as an untyped collection.
            // The invariant below is unchanged: this value is typed.
            Value::Object(_) if name == "class_priors" => {
                paths.insert(LnsConfigPath::new(path), value.clone());
            }
            Value::Object(nested) => walk_enum_payload(nested, path, paths),
            Value::Null => {}
            Value::Array(_) => panic!("no enum payload contains an untyped array"),
            Value::Bool(_) | Value::Number(_) | Value::String(_) => {
                paths.insert(LnsConfigPath::new(path), value.clone());
            }
        }
    }
}

fn walk_thresholds(
    config: &LnsSearchConfig,
    owner: &[Segment],
    paths: &mut BTreeMap<LnsConfigPath, Value>,
) {
    let Some(thresholds) = &config.neighborhood.phase_exploration.acceptance_thresholds else {
        return;
    };
    for (index, (level, limit)) in thresholds
        .schema()
        .levels()
        .iter()
        .zip(thresholds.ordered_limits())
        .enumerate()
    {
        let mut path = owner.to_vec();
        path.push(Segment::score_level(
            u64::try_from(index).expect("fixture index fits u64"),
            level.as_str(),
        ));
        paths.insert(LnsConfigPath::new(path), Value::from(*limit));
    }
}

fn walk_structured_collection(
    value: &Value,
    owner: &[Segment],
    paths: &mut BTreeMap<LnsConfigPath, Value>,
) {
    let Value::Array(entries) = value else {
        panic!("structured collection must serialize as an array");
    };
    for (index, entry) in entries.iter().enumerate() {
        let mut path = owner.to_vec();
        path.push(Segment::collection_entry(
            u64::try_from(index).expect("fixture index fits u64"),
            index.to_string(),
        ));
        paths.insert(LnsConfigPath::new(path), entry.clone());
    }
}

fn walk_schedule(value: &Value, owner: &[Segment], paths: &mut BTreeMap<LnsConfigPath, Value>) {
    let Value::Array(entries) = value else {
        panic!("schedule must serialize as an array");
    };
    for (index, entry) in entries.iter().enumerate() {
        let Value::Object(fields) = entry else {
            panic!("schedule entry must serialize as an object");
        };
        let stable_id = fields
            .get("operator_id")
            .and_then(Value::as_str)
            .expect("operator ID is transparent string");
        let mut entry_path = owner.to_vec();
        entry_path.push(Segment::collection_entry(
            u64::try_from(index).expect("fixture index fits u64"),
            stable_id,
        ));
        walk_object(
            &LnsSearchConfig::synthetic(0, 0),
            fields,
            &entry_path,
            paths,
        );
    }
}

fn push_present(value: &Value, path: Vec<Segment>, paths: &mut BTreeMap<LnsConfigPath, Value>) {
    if !value.is_null() {
        paths.insert(LnsConfigPath::new(path), value.clone());
    }
}

fn field_names(path: &[Segment]) -> Vec<&str> {
    path.iter()
        .filter_map(|segment| match segment {
            Segment::Field { name } => Some(name.as_str()),
            Segment::Variant { .. }
            | Segment::CollectionEntry { .. }
            | Segment::CollectionEntryTemplate
            | Segment::ScoreLevel { .. }
            | Segment::ScoreLevelTemplate => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use constraint_solver_core::{
        LnsConfigPath, LnsConfigPathSegment as Segment, LnsConfigSchemaKind, LnsConfigValue,
    };
    use serde_json::Value;

    use super::{canonical_default_serialized_leaf, value_conforms_to_kind};

    #[test]
    fn canonical_default_lookup_includes_absent_optional_and_empty_collection() {
        let checkpoint = LnsConfigPath::new([
            Segment::field("checkpoint"),
            Segment::field("completed_iterations"),
        ]);
        let schedule = LnsConfigPath::new([
            Segment::field("pre_lns_operators"),
            Segment::field("entries"),
        ]);

        assert_eq!(
            canonical_default_serialized_leaf(&checkpoint),
            Some(Value::Null)
        );
        assert_eq!(
            canonical_default_serialized_leaf(&schedule),
            Some(Value::Array(Vec::new()))
        );
    }

    #[test]
    fn value_kind_oracle_checks_variant_vocabulary_and_bounds() {
        let bounded = LnsConfigSchemaKind::UnsignedScalar {
            inclusive_minimum: Some(1),
            inclusive_maximum: Some(3),
        };
        let variants = LnsConfigSchemaKind::ClosedVariant {
            allowed_values: vec!["alpha".into(), "beta".into()],
        };

        assert!(value_conforms_to_kind(
            &LnsConfigValue::UnsignedScalar(2),
            &bounded
        ));
        assert!(!value_conforms_to_kind(
            &LnsConfigValue::UnsignedScalar(0),
            &bounded
        ));
        assert!(value_conforms_to_kind(
            &LnsConfigValue::ClosedVariant("beta".into()),
            &variants
        ));
        assert!(!value_conforms_to_kind(
            &LnsConfigValue::ClosedVariant("gamma".into()),
            &variants
        ));
    }
}
