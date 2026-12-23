// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Independent metadata, default, variant, and resolution oracles.

#[expect(
    dead_code,
    reason = "this integration contract consumes only the matrix portion of the shared fixture"
)]
#[path = "support/lns_config_discovery_fixture.rs"]
mod fixture;
#[path = "support/lns_config_discovery_oracle.rs"]
mod oracle;

use std::collections::{BTreeMap, BTreeSet};

use constraint_solver_core::{
    LnsConfigApplicability, LnsConfigPath, LnsConfigPathSegment as Segment,
    LnsConfigRuntimeContext, LnsConfigRuntimeResolution, LnsConfigSchemaKind, LnsConfigValue,
    LnsSearchConfig, OperatorSelectionPolicyKind, SegmentedRouletteConfig,
};

fn fields(names: &[&str]) -> LnsConfigPath {
    LnsConfigPath::new(names.iter().map(|name| Segment::field(*name)))
}

#[test]
fn matrix_values_defaults_and_resolutions_match_independent_authorities() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    assert_schema_defaults(&schema);

    for config in fixture::discovery_matrix() {
        let discovery = config
            .validate()
            .expect("matrix config validates")
            .resolved_discovery()
            .expect("matrix discovery resolves");
        let serialized = oracle::serialized_leaf_values(&config);
        for occurrence in discovery.occurrences() {
            let template = schema
                .template_for_occurrence(occurrence.path())
                .expect("occurrence joins to template");
            let occurrence_kind = match (occurrence.path().segments().last(), &template.schema_kind)
            {
                (
                    Some(Segment::CollectionEntry { .. }),
                    LnsConfigSchemaKind::OrderedCollection { entry_kind },
                ) => entry_kind.as_ref(),
                _ => &template.schema_kind,
            };
            assert!(
                oracle::value_conforms_to_kind(occurrence.configured_value(), occurrence_kind),
                "configured value violates schema at {:?}",
                occurrence.path()
            );
            assert_eq!(
                serialized.get(occurrence.path()),
                Some(&oracle::discovery_value_as_json(
                    occurrence.configured_value()
                )),
                "serde/discovery drift at {:?}",
                occurrence.path()
            );
            let occurrence_default = (occurrence.path() == &template.path)
                .then_some(template.documented_default.as_ref())
                .flatten();
            let differs =
                occurrence_default.is_some_and(|default| default != occurrence.configured_value());
            assert_eq!(
                occurrence.differs_from_default(),
                differs,
                "default-difference drift at {:?}",
                occurrence.path()
            );
            assert_eq!(
                occurrence.non_default_configured_value(),
                differs.then(|| occurrence.configured_value())
            );
            assert_eq!(
                occurrence.runtime_resolution(),
                &expected_resolution(&config, occurrence)
            );
            assert_eq!(
                occurrence.applicability(),
                expected_applicability(&config, occurrence.path()),
                "applicability drift at {:?}",
                occurrence.path()
            );
        }
    }
}

fn expected_applicability(
    config: &LnsSearchConfig,
    path: &LnsConfigPath,
) -> LnsConfigApplicability {
    if expected_enabled(config, path) {
        LnsConfigApplicability::Applicable
    } else {
        LnsConfigApplicability::Disabled
    }
}

fn expected_enabled(config: &LnsSearchConfig, path: &LnsConfigPath) -> bool {
    if let Some(entry_enabled) = schedule_entry_enabled(config, path) {
        let leaf = path.segments().last();
        return matches!(
            leaf,
            Some(Segment::Field { name }) if name == "operator_id" || name == "enabled"
        ) || entry_enabled;
    }
    if let Some(kind) = selection_payload_kind(path) {
        return config
            .neighborhood
            .operator_selection
            .kind(config.neighborhood.debug_mode)
            == kind;
    }
    ordinary_applicability(config, path)
}

/// Returns the policy kind gating a selection-variant payload path, if any.
fn selection_payload_kind(path: &LnsConfigPath) -> Option<OperatorSelectionPolicyKind> {
    if !path.starts_with(&fields(&["neighborhood", "operator_selection"])) {
        return None;
    }
    path.segments().iter().find_map(|segment| {
        let Segment::Variant { name } = segment else {
            return None;
        };
        match name.as_str() {
            "segmented-roulette" => Some(OperatorSelectionPolicyKind::SegmentedRoulette),
            "ucb" => Some(OperatorSelectionPolicyKind::Ucb),
            "dirichlet-ts" => Some(OperatorSelectionPolicyKind::DirichletTs),
            _ => None,
        }
    })
}

fn ordinary_applicability(config: &LnsSearchConfig, path: &LnsConfigPath) -> bool {
    let exploration = &config.neighborhood.phase_exploration;
    if path == &fields(&["pre_lns_operators", "max_retained_snapshot_bytes"]) {
        return config.pre_lns_operators.has_enabled_entries();
    }
    if path == &fields(&["neighborhood", "phase_exploration", "startup_iterations"]) {
        return exploration.startup_iterations > 0;
    }
    if path == &fields(&["neighborhood", "phase_exploration", "restart_iterations"]) {
        return exploration.restart_iterations > 0;
    }
    if path.starts_with(&fields(&["neighborhood", "phase_exploration"])) {
        return exploration.startup_iterations > 0 || exploration.restart_iterations > 0;
    }
    if path == &fields(&["memory", "repeat_window"]) {
        return config.memory.repeat_window > 0;
    }
    if path == &fields(&["memory", "tabu_tenure"])
        || path.starts_with(&fields(&["memory", "initial_tabu_keys"]))
    {
        return config.memory.tabu_tenure > 0;
    }
    if path == &fields(&["restart", "archive", "capacity"])
        || path == &fields(&["restart", "archive", "insertion_policy"])
        || path == &fields(&["restart", "archive", "selection_policy"])
    {
        return config.restart.archive.capacity > 0;
    }
    if path
        == &fields(&[
            "restart",
            "archive",
            "restart_after_non_improving_iterations",
        ])
    {
        return config.restart.archive.capacity > 0
            && config
                .restart
                .archive
                .restart_after_non_improving_iterations
                > 0;
    }
    if path == &fields(&["evidence", "max_final_violations"]) {
        return config.evidence.max_final_violations > 0;
    }
    true
}

fn schedule_entry_enabled(config: &LnsSearchConfig, path: &LnsConfigPath) -> Option<bool> {
    let [
        Segment::Field { name: root },
        Segment::Field { name: entries },
        Segment::CollectionEntry { stable_id, .. },
        ..,
    ] = path.segments()
    else {
        return None;
    };
    if entries != "entries" {
        return None;
    }
    match root.as_str() {
        "pre_lns_operators" => config
            .pre_lns_operators
            .entries
            .iter()
            .find(|entry| entry.operator_id.as_str() == stable_id)
            .map(|entry| entry.enabled),
        "proposal_refiners" => config
            .proposal_refiners
            .entries
            .iter()
            .find(|entry| entry.operator_id.as_str() == stable_id)
            .map(|entry| entry.enabled),
        _ => None,
    }
}

fn assert_schema_defaults(schema: &constraint_solver_core::LnsConfigSchema) {
    for field in schema.fields() {
        let Some(default) = &field.documented_default else {
            continue;
        };
        assert!(
            oracle::value_conforms_to_kind(default, &field.schema_kind),
            "documented default violates schema at {:?}",
            field.path
        );
        let serialized_default =
            oracle::canonical_default_serialized_leaf(&field.path).or_else(|| {
                matches!(default, LnsConfigValue::Optional(None)).then_some(serde_json::Value::Null)
            });
        assert_eq!(
            serialized_default,
            Some(oracle::discovery_value_as_json(default)),
            "documented default drift at {:?}",
            field.path
        );
    }
}

fn expected_resolution(
    config: &LnsSearchConfig,
    occurrence: &constraint_solver_core::ResolvedLnsConfigOccurrence,
) -> LnsConfigRuntimeResolution {
    if occurrence
        .path()
        .segments()
        .iter()
        .any(|segment| matches!(segment, Segment::ScoreLevel { .. }))
        || occurrence.path() == &fields(&["termination", "target_score"])
    {
        return LnsConfigRuntimeResolution::RequiresContext {
            context: LnsConfigRuntimeContext::ScoreSchema,
        };
    }
    if is_default_segment_length(config, occurrence.path()) {
        return LnsConfigRuntimeResolution::RequiresContext {
            context: LnsConfigRuntimeContext::EligibleActionCount,
        };
    }
    if occurrence.path() == &fields(&["neighborhood", "operator_selection"]) {
        return LnsConfigRuntimeResolution::ConfigResolved {
            value: LnsConfigValue::ClosedVariant(
                config
                    .neighborhood
                    .operator_selection
                    .kind(config.neighborhood.debug_mode)
                    .label()
                    .into(),
            ),
        };
    }
    LnsConfigRuntimeResolution::ConfigResolved {
        value: occurrence.configured_value().clone(),
    }
}

fn is_default_segment_length(config: &LnsSearchConfig, path: &LnsConfigPath) -> bool {
    path.segments()
        == [
            Segment::field("neighborhood"),
            Segment::field("operator_selection"),
            Segment::variant(OperatorSelectionPolicyKind::SegmentedRoulette.label()),
            Segment::field("config"),
            Segment::field("segment_length"),
        ]
        && config
            .neighborhood
            .operator_selection
            .segmented_config_or_default()
            .segment_length
            == SegmentedRouletteConfig::robust_default().segment_length
}

#[test]
fn matrix_exercises_every_declared_closed_variant() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    let expected = schema
        .fields()
        .iter()
        .filter_map(|field| match &field.schema_kind {
            LnsConfigSchemaKind::ClosedVariant { allowed_values } => Some((
                field.path.clone(),
                allowed_values.iter().cloned().collect::<BTreeSet<_>>(),
            )),
            LnsConfigSchemaKind::UnsignedScalar { .. }
            | LnsConfigSchemaKind::SignedScalar { .. }
            | LnsConfigSchemaKind::Boolean
            | LnsConfigSchemaKind::Optional { .. }
            | LnsConfigSchemaKind::TypedStructured { .. }
            | LnsConfigSchemaKind::OrderedCollection { .. }
            | LnsConfigSchemaKind::ScoreLevelMap { .. }
            | LnsConfigSchemaKind::StableIdScheduleEntry { .. } => None,
        })
        .collect::<BTreeMap<_, _>>();
    let mut exercised = BTreeMap::<LnsConfigPath, BTreeSet<String>>::new();
    for config in fixture::discovery_matrix() {
        let discovery = config
            .validate()
            .expect("matrix config validates")
            .resolved_discovery()
            .expect("matrix discovery resolves");
        for occurrence in discovery.occurrences() {
            let LnsConfigValue::ClosedVariant(value) = occurrence.configured_value() else {
                continue;
            };
            let template = schema
                .template_for_occurrence(occurrence.path())
                .expect("closed occurrence joins template");
            exercised
                .entry(template.path.clone())
                .or_default()
                .insert(value.clone());
        }
    }
    assert_eq!(exercised, expected);
}
