// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Canonical LNS configuration discovery and structural-drift contracts.

#![expect(
    clippy::expect_used,
    reason = "contract fixtures fail loudly at exact validation boundaries"
)]

#[path = "support/lns_config_discovery_fixture.rs"]
mod fixture;
#[path = "support/lns_config_discovery_oracle.rs"]
mod oracle;
#[path = "support/snapshot_parity.rs"]
mod snapshot_parity_support;

use std::collections::BTreeSet;

use constraint_solver_core::{
    LNS_CONFIG_DISCOVERY_SCHEMA_VERSION, LnsConfigApplicability, LnsConfigPath,
    LnsConfigPathSegment as Segment, LnsConfigResetScope, LnsConfigRuntimeContext,
    LnsConfigRuntimeResolution, LnsConfigValue, LnsOperatorId, LnsSearchConfig,
    OperatorSelectionDebugMode, OperatorSelectionPolicy, PreLnsOperatorScheduleEntry,
    SegmentedRouletteConfig,
};

fn fields(names: &[&str]) -> LnsConfigPath {
    LnsConfigPath::new(names.iter().map(|name| Segment::field(*name)))
}

fn path_has_variant(path: &LnsConfigPath, expected: &str) -> bool {
    path.segments()
        .iter()
        .any(|segment| matches!(segment, Segment::Variant { name } if name == expected))
}

fn schema_field<'schema>(
    schema: &'schema constraint_solver_core::LnsConfigSchema,
    path: &LnsConfigPath,
) -> &'schema constraint_solver_core::LnsConfigFieldSchema {
    schema
        .fields()
        .iter()
        .find(|field| &field.path == path)
        .expect("schema field must exist")
}

#[test]
fn static_schema_identity_order_uniqueness_and_typed_prefixing_are_canonical() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    assert_eq!(schema.schema_version(), LNS_CONFIG_DISCOVERY_SCHEMA_VERSION);
    assert_eq!(
        schema.sha256_hex().expect("schema digest"),
        fixture::canonical_discovery_schema_sha256()
    );
    insta::assert_snapshot!(
        "discovery_schema",
        snapshot_parity_support::pretty_json(&fixture::canonical_discovery_schema_json())
    );

    let paths = schema
        .fields()
        .iter()
        .map(|field| field.path.clone())
        .collect::<Vec<_>>();
    assert!(
        paths
            .iter()
            .zip(paths.iter().skip(1))
            .all(|(left, right)| left < right)
    );
    assert_eq!(paths.iter().collect::<BTreeSet<_>>().len(), paths.len());

    let neighborhood = fields(&["neighborhood"]);
    let filtered = round_trip_filter(&schema, &neighborhood);
    assert_ne!(filtered.fields(), []);
    assert!(
        filtered
            .fields()
            .iter()
            .all(|field| field.path.starts_with(&neighborhood))
    );
    let downstream = fields(&["repair", "search"]);
    let prefixed = filtered.with_path_prefix(&downstream);
    assert!(
        prefixed
            .fields()
            .iter()
            .all(|field| field.path.starts_with(&downstream))
    );
    assert_eq!(
        prefixed
            .fields()
            .first()
            .and_then(|field| field.path.strip_prefix(&downstream)),
        filtered.fields().first().map(|field| field.path.clone())
    );
}

#[test]
fn narrow_prefix_filters_round_trip_with_explicit_external_operands() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    for prefix in [
        fields(&["restart", "archive", "capacity"]),
        LnsConfigPath::new([
            Segment::field("neighborhood"),
            Segment::field("operator_selection"),
            Segment::variant("segmented-roulette"),
            Segment::field("config"),
            Segment::field("minimum_weight"),
        ]),
        fields(&["checkpoint", "completed_iterations"]),
    ] {
        let filtered = round_trip_filter(&schema, &prefix);
        assert_eq!(filtered.fields().len(), 1, "exact leaf filter {prefix:?}");
        assert!(filtered.constraints().iter().any(|descriptor| {
            descriptor.operands.iter().any(|operand| {
                operand.scope
                    == constraint_solver_core::LnsConfigConstraintOperandScope::ExternalTemplate
            })
        }));
    }
}

fn round_trip_filter(
    schema: &constraint_solver_core::LnsConfigSchema,
    prefix: &LnsConfigPath,
) -> constraint_solver_core::LnsConfigSchema {
    let filtered = schema.filter_path_prefix(prefix);
    assert_eq!(
        serde_json::from_slice::<constraint_solver_core::LnsConfigSchema>(
            &filtered
                .canonical_json()
                .expect("filtered schema serializes"),
        )
        .expect("filtered schema decodes through checked construction"),
        filtered,
        "checked schema round trip must preserve the exact projection"
    );
    filtered
}

#[test]
fn all_variant_matrix_matches_serde_leaf_oracle_one_for_one() {
    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    let schema_paths = schema
        .fields()
        .iter()
        .map(|field| field.path.clone())
        .collect::<BTreeSet<_>>();
    let mut exercised_templates = BTreeSet::new();

    for config in fixture::discovery_matrix() {
        let validated = config.validate().expect("matrix config validates");
        let discovery = validated.resolved_discovery().expect("resolved discovery");
        let actual = discovery
            .occurrences()
            .iter()
            .map(|occurrence| occurrence.path().clone())
            .collect::<BTreeSet<_>>();
        let serialized_values = oracle::serialized_leaf_values(&config);
        assert_eq!(actual, serialized_values.keys().cloned().collect());
        assert_eq!(discovery.source_config_sha256(), validated.sha256_hex());
        assert_eq!(
            discovery.schema_version(),
            LNS_CONFIG_DISCOVERY_SCHEMA_VERSION
        );
        for occurrence in discovery.occurrences() {
            let template = schema
                .template_for_occurrence(occurrence.path())
                .expect("every occurrence has a public template join");
            assert!(schema_paths.contains(&template.path));
            exercised_templates.insert(template.path.clone());
            assert_eq!(
                serialized_values.get(occurrence.path()),
                Some(&oracle::discovery_value_as_json(
                    occurrence.configured_value()
                )),
                "configured value drift at {:?}",
                occurrence.path()
            );
        }
    }

    for container in [
        fields(&["neighborhood", "phase_exploration", "acceptance_thresholds"]),
        fields(&["memory", "initial_tabu_keys"]),
        fields(&["pre_lns_operators", "entries"]),
        fields(&["proposal_refiners", "entries"]),
    ] {
        exercised_templates.insert(container);
    }
    assert_eq!(exercised_templates, schema_paths);
}

#[test]
fn resolved_matrix_has_exact_native_browser_bytes_and_digests() {
    assert!(fixture::discovery_matrix_is_internally_consistent());
    assert_ne!(fixture::canonical_resolved_matrix_json(), Vec::<u8>::new());
    insta::assert_snapshot!(
        "resolved_matrix",
        snapshot_parity_support::pretty_json(&fixture::canonical_resolved_matrix_json())
    );
}

#[test]
fn inactive_shapes_are_not_fabricated_and_context_is_not_claimed_resolved() {
    let default = LnsSearchConfig::synthetic(1, 3)
        .validate()
        .expect("default validates")
        .resolved_discovery()
        .expect("default resolves");
    assert!(default.occurrences().iter().all(|occurrence| {
        !occurrence.path().segments().iter().any(|segment| {
            matches!(
                segment,
                Segment::CollectionEntry { .. } | Segment::ScoreLevel { .. }
            )
        })
    }));
    assert!(
        default
            .occurrences()
            .iter()
            .all(|occurrence| !path_has_variant(occurrence.path(), "segmented-roulette"))
    );

    let mut segmented = LnsSearchConfig::synthetic(1, 3);
    segmented.neighborhood.operator_selection = OperatorSelectionPolicy::SegmentedRoulette {
        config: SegmentedRouletteConfig::robust_default(),
    };
    let segmented_discovery = segmented
        .validate()
        .expect("segmented validates")
        .resolved_discovery()
        .expect("segmented resolves");
    let segment_length = segmented_discovery
        .occurrences()
        .iter()
        .find(|occurrence| {
            occurrence.path()
                == &LnsConfigPath::new([
                    Segment::field("neighborhood"),
                    Segment::field("operator_selection"),
                    Segment::variant("segmented-roulette"),
                    Segment::field("config"),
                    Segment::field("segment_length"),
                ])
        })
        .expect("default segmented length occurrence");
    assert_eq!(
        segment_length.runtime_resolution(),
        &LnsConfigRuntimeResolution::RequiresContext {
            context: LnsConfigRuntimeContext::EligibleActionCount
        }
    );

    let mut round_robin = LnsSearchConfig::synthetic(2, 3);
    round_robin.neighborhood.operator_selection = OperatorSelectionPolicy::RoundRobin;
    let round_robin_discovery = round_robin
        .validate()
        .expect("round robin validates")
        .resolved_discovery()
        .expect("round robin resolves");
    assert!(
        round_robin_discovery
            .occurrences()
            .iter()
            .all(|occurrence| !path_has_variant(occurrence.path(), "segmented-roulette"))
    );
}

#[test]
fn debug_override_separates_configured_and_effective_selector() {
    let mut overridden = LnsSearchConfig::synthetic(0x777, 13);
    overridden.neighborhood.debug_mode = OperatorSelectionDebugMode::ForceRoundRobin;
    let discovery = overridden
        .validate()
        .expect("override config validates")
        .resolved_discovery()
        .expect("override discovery resolves");
    let selection_path = fields(&["neighborhood", "operator_selection"]);
    let selection = discovery
        .occurrences()
        .iter()
        .find(|occurrence| occurrence.path() == &selection_path)
        .expect("selection occurrence");
    assert_eq!(
        selection.configured_value(),
        &LnsConfigValue::ClosedVariant("ucb".into())
    );
    assert_eq!(
        selection.runtime_resolution(),
        &LnsConfigRuntimeResolution::ConfigResolved {
            value: LnsConfigValue::ClosedVariant("round-robin".into())
        }
    );
    assert!(
        discovery
            .occurrences()
            .iter()
            .filter(|occurrence| path_has_variant(occurrence.path(), "ucb"))
            .all(|occurrence| occurrence.applicability() == LnsConfigApplicability::Disabled)
    );
}

#[test]
fn score_context_and_schedule_scopes_are_explicit() {
    let scored = fixture::discovery_matrix()
        .into_iter()
        .find(|config| {
            config
                .neighborhood
                .phase_exploration
                .acceptance_thresholds
                .is_some()
                && config.termination.target_score.is_some()
        })
        .expect("matrix contains score-dependent config")
        .validate()
        .expect("score-dependent config validates")
        .resolved_discovery()
        .expect("score-dependent discovery resolves");
    assert!(
        scored
            .occurrences()
            .iter()
            .filter(|occurrence| {
                occurrence.path() == &fields(&["termination", "target_score"])
                    || occurrence
                        .path()
                        .segments()
                        .iter()
                        .any(|segment| matches!(segment, Segment::ScoreLevel { .. }))
            })
            .all(|occurrence| {
                occurrence.runtime_resolution()
                    == &LnsConfigRuntimeResolution::RequiresContext {
                        context: LnsConfigRuntimeContext::ScoreSchema,
                    }
            })
    );

    let schema = LnsSearchConfig::discovery_schema().expect("schema");
    assert_schedule_scopes(&schema);
}

fn assert_schedule_scopes(schema: &constraint_solver_core::LnsConfigSchema) {
    for (root, expected) in [
        ("pre_lns_operators", LnsConfigResetScope::PerNamedVisit),
        ("proposal_refiners", LnsConfigResetScope::PerNamedInput),
    ] {
        for leaf in [
            if root == "pre_lns_operators" {
                "max_drafts_per_visit"
            } else {
                "max_outputs_per_input"
            },
            "max_draft_attempts_per_invocation",
        ] {
            let path = LnsConfigPath::new([
                Segment::field(root),
                Segment::field("entries"),
                Segment::collection_entry_template(),
                Segment::field(leaf),
            ]);
            assert_eq!(
                schema_field(schema, &path).semantics.reset_scope,
                Some(expected),
                "schedule limit {path:?} must expose its named reset scope"
            );
        }
    }
}

#[test]
fn disabled_present_schedule_entries_remain_occurrences_but_do_not_become_active() {
    let mut config = LnsSearchConfig::synthetic(3, 5);
    let mut entry =
        PreLnsOperatorScheduleEntry::enabled(LnsOperatorId::from("disabled:seed"), 2, 3);
    entry.enabled = false;
    config.pre_lns_operators.entries.push(entry);
    let discovery = config
        .validate()
        .expect("disabled entry validates")
        .resolved_discovery()
        .expect("disabled entry resolves");
    let occurrences = discovery
        .occurrences()
        .iter()
        .filter(|occurrence| {
            occurrence.path().segments().iter().any(|segment| {
                matches!(segment, Segment::CollectionEntry { stable_id, .. } if stable_id == "disabled:seed")
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(occurrences.len(), 8);
    assert_eq!(
        occurrences
            .iter()
            .filter(|occurrence| occurrence.applicability() == LnsConfigApplicability::Applicable)
            .count(),
        2
    );
}
