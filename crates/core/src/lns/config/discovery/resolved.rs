// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Resolved occurrence projection for validated canonical LNS configuration.

#[path = "resolved/schedules.rs"]
mod schedules;
#[path = "resolved/selection.rs"]
mod selection;
#[path = "resolved/support.rs"]
mod support;

use schedules::{pre_lns_occurrences, refiner_occurrences};
use support::{
    applicability, collection_path, configured, configured_selection_name, debug_name,
    effective_selection_name, field_path, index_to_u64, scalar, score_level_path, structured,
    variant_path,
};

use super::{
    LnsConfigApplicability as Applicability, LnsConfigDiscoveryError,
    LnsConfigRuntimeContext as RuntimeContext, LnsConfigRuntimeResolution as RuntimeResolution,
    LnsConfigValue as Value, ResolvedLnsConfigDiscovery, ResolvedLnsConfigOccurrence as Occurrence,
};
use super::{
    common::{ACCEPTANCE_PATH, EVIDENCE_KIND_PATH, acceptance_label, evidence_kind_label},
    segmented::SegmentedField,
    ucb::UcbField,
};
use crate::{
    LnsRunLimit, LnsSearchConfig, MultiLevelAcceptancePolicyConfig, OperatorSelectionPolicyKind,
    SegmentedRouletteConfig, UcbConfig,
};

#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent discovery module re-exports this projection to config validation"
)]
pub(crate) fn resolved(
    config: &LnsSearchConfig,
    source_config_sha256: &str,
) -> Result<ResolvedLnsConfigDiscovery, LnsConfigDiscoveryError> {
    let defaults = LnsSearchConfig::synthetic(0, 0);
    let mut occurrences = root_occurrences(config, &defaults);
    occurrences.extend(neighborhood_occurrences(config, &defaults));
    occurrences.extend(trajectory_occurrences(config, &defaults));
    occurrences.extend(memory_archive_occurrences(config, &defaults)?);
    occurrences.extend(termination_evidence_occurrences(config, &defaults)?);
    occurrences.extend(pre_lns_occurrences(config)?);
    occurrences.extend(refiner_occurrences(config)?);
    ResolvedLnsConfigDiscovery::new(source_config_sha256, occurrences)
}

fn root_occurrences(config: &LnsSearchConfig, defaults: &LnsSearchConfig) -> Vec<Occurrence> {
    vec![configured(
        field_path(&["schema_version"]),
        Value::UnsignedScalar(u64::from(config.schema_version)),
        Some(Value::UnsignedScalar(u64::from(defaults.schema_version))),
        Applicability::Applicable,
    )]
}

fn neighborhood_occurrences(
    config: &LnsSearchConfig,
    defaults: &LnsSearchConfig,
) -> Vec<Occurrence> {
    let actual = &config.neighborhood;
    let default = &defaults.neighborhood;
    let exploration = &actual.phase_exploration;
    let default_exploration = &default.phase_exploration;
    let exploration_enabled =
        exploration.startup_iterations > 0 || exploration.restart_iterations > 0;
    let exploration_applicability = applicability(exploration_enabled);
    let mut selection = configured(
        field_path(&["neighborhood", "operator_selection"]),
        Value::ClosedVariant(configured_selection_name(&actual.operator_selection)),
        Some(Value::ClosedVariant(configured_selection_name(
            &default.operator_selection,
        ))),
        Applicability::Applicable,
    );
    selection.set_runtime_resolution(RuntimeResolution::ConfigResolved {
        value: Value::ClosedVariant(effective_selection_name(
            &actual.operator_selection,
            actual.debug_mode,
        )),
    });
    let mut occurrences = vec![
        scalar(
            &["neighborhood", "phase_exploration", "startup_iterations"],
            exploration.startup_iterations,
            Some(default_exploration.startup_iterations),
            applicability(exploration.startup_iterations > 0),
        ),
        scalar(
            &["neighborhood", "phase_exploration", "restart_iterations"],
            exploration.restart_iterations,
            Some(default_exploration.restart_iterations),
            applicability(exploration.restart_iterations > 0),
        ),
        scalar(
            &["neighborhood", "phase_exploration", "max_sequence_depth"],
            u64::from(exploration.max_sequence_depth),
            Some(u64::from(default_exploration.max_sequence_depth)),
            exploration_applicability,
        ),
        scalar(
            &[
                "neighborhood",
                "phase_exploration",
                "operator_repeat_attempts",
            ],
            u64::from(exploration.operator_repeat_attempts),
            Some(u64::from(default_exploration.operator_repeat_attempts)),
            exploration_applicability,
        ),
        selection,
        configured(
            field_path(&["neighborhood", "debug_mode"]),
            Value::ClosedVariant(debug_name(actual.debug_mode)),
            Some(Value::ClosedVariant(debug_name(default.debug_mode))),
            Applicability::Applicable,
        ),
    ];
    if let Some(thresholds) = &exploration.acceptance_thresholds {
        for (index, (level, limit)) in thresholds
            .schema()
            .levels()
            .iter()
            .zip(thresholds.ordered_limits())
            .enumerate()
        {
            let mut occurrence = configured(
                score_level_path(
                    &["neighborhood", "phase_exploration", "acceptance_thresholds"],
                    index,
                    level.as_str(),
                ),
                Value::SignedScalar(*limit),
                None,
                exploration_applicability,
            );
            occurrence.set_runtime_resolution(RuntimeResolution::RequiresContext {
                context: RuntimeContext::ScoreSchema,
            });
            occurrences.push(occurrence);
        }
    }
    occurrences.extend(selection::selection_policy_occurrences(
        &actual.operator_selection,
        actual.debug_mode,
    ));
    occurrences
}

fn ucb_occurrences(policy: UcbConfig, effective_ucb: bool) -> Vec<Occurrence> {
    let defaults = UcbConfig::robust_default();
    let owner = &["neighborhood", "operator_selection"];
    let variant = OperatorSelectionPolicyKind::Ucb.label();
    UcbField::ALL
        .into_iter()
        .filter_map(|descriptor| {
            // Disabled optional knobs have no serialized leaf, so they
            // produce no occurrence (mirroring the serde-leaf contract).
            let value = descriptor.configured_value(policy)?;
            Some(configured(
                variant_path(owner, variant, &["config", descriptor.name()]),
                value,
                Some(descriptor.documented_default(defaults)),
                applicability(effective_ucb),
            ))
        })
        .collect()
}

fn segmented_occurrences(
    policy: SegmentedRouletteConfig,
    effective_segmented: bool,
) -> Vec<Occurrence> {
    let defaults = SegmentedRouletteConfig::robust_default();
    let owner = &["neighborhood", "operator_selection"];
    let variant = OperatorSelectionPolicyKind::SegmentedRoulette.label();
    SegmentedField::ALL
        .into_iter()
        .map(|descriptor| {
            let value = descriptor.value(policy);
            let default = descriptor.value(defaults);
            let mut occurrence = configured(
                variant_path(owner, variant, &["config", descriptor.name()]),
                Value::UnsignedScalar(value),
                Some(Value::UnsignedScalar(default)),
                applicability(effective_segmented),
            );
            if descriptor.requires_runtime_context() && value == default {
                occurrence.set_runtime_resolution(RuntimeResolution::RequiresContext {
                    context: RuntimeContext::EligibleActionCount,
                });
            }
            occurrence
        })
        .collect()
}

fn trajectory_occurrences(config: &LnsSearchConfig, defaults: &LnsSearchConfig) -> Vec<Occurrence> {
    let actual = &config.trajectory;
    let default = &defaults.trajectory;
    let mut occurrences = vec![
        configured(
            field_path(&ACCEPTANCE_PATH),
            Value::ClosedVariant(acceptance_label(&actual.acceptance).into()),
            Some(Value::ClosedVariant(
                acceptance_label(&default.acceptance).into(),
            )),
            Applicability::Applicable,
        ),
        configured(
            field_path(&["trajectory", "final_state_policy"]),
            Value::ClosedVariant(actual.final_state_policy.label().into()),
            Some(Value::ClosedVariant(
                default.final_state_policy.label().into(),
            )),
            Applicability::Applicable,
        ),
    ];
    if let MultiLevelAcceptancePolicyConfig::Late { history_len } = actual.acceptance {
        occurrences.push(configured(
            variant_path(&ACCEPTANCE_PATH, "Late", &["history_len"]),
            Value::UnsignedScalar(index_to_u64(history_len)),
            None,
            Applicability::Applicable,
        ));
    }
    occurrences
}

fn memory_archive_occurrences(
    config: &LnsSearchConfig,
    defaults: &LnsSearchConfig,
) -> Result<Vec<Occurrence>, LnsConfigDiscoveryError> {
    let memory = &config.memory;
    let default_memory = &defaults.memory;
    let archive = &config.restart.archive;
    let default_archive = &defaults.restart.archive;
    let archive_enabled = archive.capacity > 0;
    let mut occurrences = vec![
        scalar(
            &["memory", "repeat_window"],
            index_to_u64(memory.repeat_window),
            Some(index_to_u64(default_memory.repeat_window)),
            applicability(memory.repeat_window > 0),
        ),
        scalar(
            &["memory", "tabu_tenure"],
            memory.tabu_tenure,
            Some(default_memory.tabu_tenure),
            applicability(memory.tabu_tenure > 0),
        ),
        scalar(
            &["restart", "archive", "capacity"],
            index_to_u64(archive.capacity),
            Some(index_to_u64(default_archive.capacity)),
            applicability(archive_enabled),
        ),
        scalar(
            &[
                "restart",
                "archive",
                "restart_after_non_improving_iterations",
            ],
            archive.restart_after_non_improving_iterations,
            Some(default_archive.restart_after_non_improving_iterations),
            applicability(archive_enabled && archive.restart_after_non_improving_iterations > 0),
        ),
        configured(
            field_path(&["restart", "archive", "insertion_policy"]),
            Value::ClosedVariant(archive.insertion_policy.label().into()),
            Some(Value::ClosedVariant(
                default_archive.insertion_policy.label().into(),
            )),
            applicability(archive_enabled),
        ),
        configured(
            field_path(&["restart", "archive", "selection_policy"]),
            Value::ClosedVariant(archive.selection_policy.label().into()),
            Some(Value::ClosedVariant(
                default_archive.selection_policy.label().into(),
            )),
            applicability(archive_enabled),
        ),
    ];
    for (index, key) in memory.initial_tabu_keys.iter().enumerate() {
        occurrences.push(configured(
            collection_path(
                &["memory", "initial_tabu_keys"],
                index,
                &index.to_string(),
                &[],
            ),
            structured("tabu-key/v1", key)?,
            None,
            applicability(memory.tabu_tenure > 0),
        ));
    }
    Ok(occurrences)
}

fn termination_evidence_occurrences(
    config: &LnsSearchConfig,
    defaults: &LnsSearchConfig,
) -> Result<Vec<Occurrence>, LnsConfigDiscoveryError> {
    let mut occurrences = Vec::new();
    match config.termination.limit {
        LnsRunLimit::DeterministicIterations {
            seed,
            max_iterations,
        } => {
            occurrences.push(configured(
                field_path(&["termination", "limit"]),
                Value::ClosedVariant("deterministic-iterations".into()),
                None,
                Applicability::Applicable,
            ));
            occurrences.push(configured(
                variant_path(
                    &["termination", "limit"],
                    "deterministic-iterations",
                    &["seed"],
                ),
                Value::UnsignedScalar(seed),
                None,
                Applicability::Applicable,
            ));
            occurrences.push(configured(
                variant_path(
                    &["termination", "limit"],
                    "deterministic-iterations",
                    &["max_iterations"],
                ),
                Value::UnsignedScalar(max_iterations),
                None,
                Applicability::Applicable,
            ));
        }
        LnsRunLimit::PreviewWallClock {
            seed,
            max_milliseconds,
        } => {
            occurrences.push(configured(
                field_path(&["termination", "limit"]),
                Value::ClosedVariant("preview-wall-clock".into()),
                None,
                Applicability::Applicable,
            ));
            occurrences.push(configured(
                variant_path(&["termination", "limit"], "preview-wall-clock", &["seed"]),
                Value::UnsignedScalar(seed),
                None,
                Applicability::Applicable,
            ));
            occurrences.push(configured(
                variant_path(
                    &["termination", "limit"],
                    "preview-wall-clock",
                    &["max_milliseconds"],
                ),
                Value::UnsignedScalar(max_milliseconds),
                None,
                Applicability::Applicable,
            ));
        }
    }
    if let Some(target) = &config.termination.target_score {
        let mut occurrence = configured(
            field_path(&["termination", "target_score"]),
            Value::Optional(Some(Box::new(structured("evaluated-score/v1", target)?))),
            Some(Value::Optional(None)),
            Applicability::Applicable,
        );
        occurrence.set_runtime_resolution(RuntimeResolution::RequiresContext {
            context: RuntimeContext::ScoreSchema,
        });
        occurrences.push(occurrence);
    }
    if let Some(checkpoint) = config.checkpoint.completed_iterations {
        occurrences.push(configured(
            field_path(&["checkpoint", "completed_iterations"]),
            Value::Optional(Some(Box::new(Value::UnsignedScalar(checkpoint)))),
            Some(Value::Optional(None)),
            Applicability::Applicable,
        ));
    }
    occurrences.extend(evidence_occurrences(config, defaults));
    occurrences.push(pre_lns_resource_limit_occurrence(config, defaults));
    Ok(occurrences)
}

fn pre_lns_resource_limit_occurrence(
    config: &LnsSearchConfig,
    defaults: &LnsSearchConfig,
) -> Occurrence {
    scalar(
        &["pre_lns_operators", "max_retained_snapshot_bytes"],
        config.pre_lns_operators.max_retained_snapshot_bytes,
        Some(defaults.pre_lns_operators.max_retained_snapshot_bytes),
        applicability(config.pre_lns_operators.has_enabled_entries()),
    )
}

fn evidence_occurrences(config: &LnsSearchConfig, defaults: &LnsSearchConfig) -> [Occurrence; 4] {
    [
        configured(
            field_path(&EVIDENCE_KIND_PATH),
            Value::ClosedVariant(evidence_kind_label(config.evidence.kind).into()),
            Some(Value::ClosedVariant(
                evidence_kind_label(defaults.evidence.kind).into(),
            )),
            Applicability::Applicable,
        ),
        scalar(
            &["evidence", "max_final_violations"],
            config.evidence.max_final_violations,
            Some(defaults.evidence.max_final_violations),
            applicability(config.evidence.max_final_violations > 0),
        ),
        scalar(
            &["evidence", "max_referenced_payload_bytes_per_visit"],
            config.evidence.max_referenced_payload_bytes_per_visit,
            Some(defaults.evidence.max_referenced_payload_bytes_per_visit),
            Applicability::Applicable,
        ),
        scalar(
            &["evidence", "max_referenced_subjects_per_visit"],
            config.evidence.max_referenced_subjects_per_visit,
            Some(defaults.evidence.max_referenced_subjects_per_visit),
            Applicability::Applicable,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use crate::LnsSearchConfig;

    #[test]
    fn default_projection_is_bound_and_omits_empty_collections() {
        let validated = LnsSearchConfig::synthetic(7, 11).validate().unwrap();
        let discovery = validated.resolved_discovery().unwrap();

        assert_eq!(discovery.source_config_sha256(), validated.sha256_hex());
        assert_ne!(discovery.occurrences(), []);
        assert!(discovery.occurrences().iter().all(|occurrence| {
            !occurrence.path().segments().iter().any(|segment| {
                matches!(
                    segment,
                    super::super::LnsConfigPathSegment::CollectionEntry { .. }
                )
            })
        }));
    }
}
