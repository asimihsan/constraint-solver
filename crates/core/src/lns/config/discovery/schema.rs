// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Static authoring-schema projection for canonical LNS configuration.

use std::sync::OnceLock;

#[path = "schema/schedules.rs"]
mod schedules;
#[path = "schema/support.rs"]
mod support;

use schedules::schedule_fields;
use support::{
    closed, comparison, field, final_state_name, ids, numeric_default, optional_score_level_field,
    path, plain, structured_kind, unsigned, usize_default, variant_field, variant_selected, work,
};

use super::{
    LnsConfigComparator as Comparator, LnsConfigComparisonReference as Reference,
    LnsConfigCountedEvent as Event, LnsConfigDiscoveryError, LnsConfigFieldSchema, LnsConfigSchema,
    LnsConfigSchemaKind as Kind, LnsConfigValue as Value, LnsConfigZeroSemantics as Zero,
};
use super::{
    common::{
        ACCEPTANCE_PATH, ACCEPTANCE_VARIANTS, EVIDENCE_KIND_PATH, EVIDENCE_KIND_VARIANTS,
        acceptance_label, evidence_kind_label,
    },
    segmented::SegmentedField,
    ucb::UcbField,
};
use crate::{
    LNS_SEARCH_CONFIG_SCHEMA_VERSION, LnsConfigUnit, LnsSearchConfig, OperatorSelectionPolicyKind,
    SegmentedRouletteConfig,
};

use super::super::rules::{self, LNS_CONFIG_POSITIVE_COUNT_MIN, LnsConfigRule as Rule};

#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent discovery module re-exports this projection to the config API"
)]
pub(crate) fn schema() -> Result<LnsConfigSchema, LnsConfigDiscoveryError> {
    static SCHEMA: OnceLock<Result<LnsConfigSchema, LnsConfigDiscoveryError>> = OnceLock::new();
    SCHEMA.get_or_init(build_schema).clone()
}

fn build_schema() -> Result<LnsConfigSchema, LnsConfigDiscoveryError> {
    let defaults = LnsSearchConfig::synthetic(0, 0);
    let mut fields = root_fields(&defaults);
    fields.extend(neighborhood_fields(&defaults));
    fields.extend(trajectory_fields(&defaults));
    fields.extend(memory_archive_fields(&defaults));
    fields.extend(termination_evidence_fields(&defaults));
    fields.extend(schedule_fields());
    fields.extend(pre_lns_resource_limit_fields(&defaults));
    LnsConfigSchema::new(fields, rules::constraint_descriptors())
}

fn pre_lns_resource_limit_fields(defaults: &LnsSearchConfig) -> Vec<LnsConfigFieldSchema> {
    vec![numeric_default(
        &["pre_lns_operators", "max_retained_snapshot_bytes"],
        defaults.pre_lns_operators.max_retained_snapshot_bytes,
        unsigned(Some(0), None),
        work(LnsConfigUnit::Bytes, Event::RetainedRecord, Zero::Disables),
    )]
}

fn root_fields(defaults: &LnsSearchConfig) -> Vec<LnsConfigFieldSchema> {
    vec![
        field(
            &["schema_version"],
            unsigned(Some(1), Some(u64::from(LNS_SEARCH_CONFIG_SCHEMA_VERSION))),
            plain(Zero::Invalid),
        )
        .with_documented_default(Value::UnsignedScalar(u64::from(defaults.schema_version)))
        .with_constraint_ids(ids(&[Rule::ScalarInclusiveRange])),
    ]
}

fn neighborhood_fields(defaults: &LnsSearchConfig) -> Vec<LnsConfigFieldSchema> {
    let exploration = &defaults.neighborhood.phase_exploration;
    let mut fields = vec![
        numeric_default(
            &["neighborhood", "phase_exploration", "startup_iterations"],
            exploration.startup_iterations,
            unsigned(Some(0), None),
            work(
                LnsConfigUnit::CompletedIterations,
                Event::ExplorationProbe,
                Zero::Disables,
            ),
        ),
        numeric_default(
            &["neighborhood", "phase_exploration", "restart_iterations"],
            exploration.restart_iterations,
            unsigned(Some(0), None),
            work(
                LnsConfigUnit::CompletedIterations,
                Event::ExplorationProbe,
                Zero::Disables,
            ),
        ),
        numeric_default(
            &["neighborhood", "phase_exploration", "max_sequence_depth"],
            u64::from(exploration.max_sequence_depth),
            unsigned(
                Some(LNS_CONFIG_POSITIVE_COUNT_MIN),
                Some(u64::from(u8::MAX)),
            ),
            work(LnsConfigUnit::Count, Event::AppliedStep, Zero::Invalid),
        )
        .with_constraint_ids(ids(&[Rule::ScalarInclusiveRange])),
        numeric_default(
            &[
                "neighborhood",
                "phase_exploration",
                "operator_repeat_attempts",
            ],
            u64::from(exploration.operator_repeat_attempts),
            unsigned(
                Some(LNS_CONFIG_POSITIVE_COUNT_MIN),
                Some(u64::from(u32::MAX)),
            ),
            work(LnsConfigUnit::Count, Event::Proposal, Zero::Invalid),
        )
        .with_constraint_ids(ids(&[Rule::ScalarInclusiveRange])),
        field(
            &["neighborhood", "phase_exploration", "acceptance_thresholds"],
            Kind::Optional {
                value_kind: Box::new(Kind::ScoreLevelMap {
                    value_kind: Box::new(Kind::SignedScalar {
                        inclusive_minimum: Some(0),
                        inclusive_maximum: Some(i64::MAX),
                    }),
                }),
            },
            comparison(Comparator::ComponentwiseDeterioration, Reference::Current),
        )
        .with_documented_default(Value::Optional(None))
        .with_constraint_ids(ids(&[Rule::ThresholdScoreSchemaCoverage])),
        optional_score_level_field(
            &["neighborhood", "phase_exploration", "acceptance_thresholds"],
            Kind::SignedScalar {
                inclusive_minimum: Some(0),
                inclusive_maximum: Some(i64::MAX),
            },
            comparison(Comparator::ComponentwiseDeterioration, Reference::Current),
        )
        .with_constraint_ids(ids(&[Rule::ThresholdScoreSchemaCoverage])),
        field(
            &["neighborhood", "operator_selection"],
            closed(&[
                OperatorSelectionPolicyKind::UniformRandom.label(),
                OperatorSelectionPolicyKind::RoundRobin.label(),
                OperatorSelectionPolicyKind::StaticWeighted.label(),
                OperatorSelectionPolicyKind::SegmentedRoulette.label(),
                OperatorSelectionPolicyKind::Ucb.label(),
                OperatorSelectionPolicyKind::DirichletTs.label(),
            ]),
            plain(Zero::Value),
        )
        .with_documented_default(Value::ClosedVariant(
            OperatorSelectionPolicyKind::Ucb.label().into(),
        )),
        field(
            &["neighborhood", "debug_mode"],
            closed(&["none", "force-round-robin", "force-static-weighted"]),
            plain(Zero::Value),
        )
        .with_documented_default(Value::ClosedVariant("none".into())),
    ];
    fields.extend(segmented_roulette_fields());
    fields.extend(ucb_fields());
    fields.extend(support::dirichlet_ts_fields());
    fields
}

fn ucb_fields() -> Vec<LnsConfigFieldSchema> {
    let defaults = crate::UcbConfig::robust_default();
    let selection_path = path(&["neighborhood", "operator_selection"]);
    let variant = OperatorSelectionPolicyKind::Ucb.label();
    let ucb_active = variant_selected(&selection_path, variant);
    UcbField::ALL
        .into_iter()
        .map(|descriptor| {
            variant_field(
                &["neighborhood", "operator_selection"],
                variant,
                &["config", descriptor.name()],
                descriptor.schema_kind(),
                descriptor.semantics(),
                ucb_active.clone(),
            )
            .with_documented_default(descriptor.documented_default(defaults))
            .with_constraint_ids(descriptor.constraints())
        })
        .collect()
}

fn segmented_roulette_fields() -> Vec<LnsConfigFieldSchema> {
    let segmented = SegmentedRouletteConfig::robust_default();
    let selection_path = path(&["neighborhood", "operator_selection"]);
    let variant = OperatorSelectionPolicyKind::SegmentedRoulette.label();
    let segmented_active = variant_selected(&selection_path, variant);
    SegmentedField::ALL
        .into_iter()
        .map(|descriptor| {
            variant_field(
                &["neighborhood", "operator_selection"],
                variant,
                &["config", descriptor.name()],
                unsigned(Some(descriptor.minimum()), Some(descriptor.maximum())),
                descriptor.semantics(),
                segmented_active.clone(),
            )
            .with_documented_default(Value::UnsignedScalar(descriptor.value(segmented)))
            .with_constraint_ids(descriptor.constraints())
        })
        .collect()
}

fn trajectory_fields(defaults: &LnsSearchConfig) -> Vec<LnsConfigFieldSchema> {
    let acceptance_path = path(&ACCEPTANCE_PATH);
    vec![
        field(
            &ACCEPTANCE_PATH,
            closed(&ACCEPTANCE_VARIANTS),
            comparison(Comparator::LexicographicScore, Reference::Current),
        )
        .with_documented_default(Value::ClosedVariant(
            acceptance_label(&defaults.trajectory.acceptance).into(),
        )),
        variant_field(
            &ACCEPTANCE_PATH,
            "Late",
            &["history_len"],
            unsigned(
                Some(LNS_CONFIG_POSITIVE_COUNT_MIN),
                Some(super::super::LNS_CONFIG_COMMON_USIZE_MAX),
            ),
            work(LnsConfigUnit::Count, Event::AppliedStep, Zero::Invalid),
            variant_selected(&acceptance_path, "Late"),
        )
        .with_constraint_ids(ids(&[
            Rule::ScalarInclusiveRange,
            Rule::PlatformStableCount,
            Rule::VariantActivation,
        ])),
        field(
            &["trajectory", "final_state_policy"],
            closed(&["last-accepted", "restore-best-known"]),
            comparison(Comparator::LexicographicScore, Reference::BestSoFar),
        )
        .with_documented_default(Value::ClosedVariant(final_state_name(
            defaults.trajectory.final_state_policy,
        ))),
    ]
}

fn memory_archive_fields(defaults: &LnsSearchConfig) -> Vec<LnsConfigFieldSchema> {
    let memory = &defaults.memory;
    let archive = &defaults.restart.archive;
    vec![
        numeric_default(
            &["memory", "repeat_window"],
            usize_default(memory.repeat_window),
            unsigned(Some(0), Some(super::super::LNS_CONFIG_COMMON_USIZE_MAX)),
            work(LnsConfigUnit::Count, Event::AppliedStep, Zero::Disables),
        )
        .with_constraint_ids(ids(&[Rule::PlatformStableCount])),
        numeric_default(
            &["memory", "tabu_tenure"],
            memory.tabu_tenure,
            unsigned(Some(0), None),
            work(
                LnsConfigUnit::CompletedIterations,
                Event::CompletedIteration,
                Zero::Disables,
            ),
        ),
        field(
            &["memory", "initial_tabu_keys"],
            Kind::OrderedCollection {
                entry_kind: Box::new(structured_kind("tabu-key/v1")),
            },
            plain(Zero::Disables),
        )
        .with_documented_default(Value::OrderedCollection(Vec::new())),
        numeric_default(
            &["restart", "archive", "capacity"],
            usize_default(archive.capacity),
            unsigned(Some(0), Some(super::super::LNS_CONFIG_COMMON_USIZE_MAX)),
            work(LnsConfigUnit::Count, Event::RetainedRecord, Zero::Disables),
        )
        .with_constraint_ids(ids(&[
            Rule::PlatformStableCount,
            Rule::ArchiveRestartRequiresCapacity,
        ])),
        numeric_default(
            &[
                "restart",
                "archive",
                "restart_after_non_improving_iterations",
            ],
            archive.restart_after_non_improving_iterations,
            unsigned(Some(0), None),
            work(
                LnsConfigUnit::CompletedIterations,
                Event::CompletedIteration,
                Zero::Disables,
            ),
        )
        .with_constraint_ids(ids(&[Rule::ArchiveRestartRequiresCapacity])),
        field(
            &["restart", "archive", "insertion_policy"],
            closed(&["best-score-then-diversity", "best-score-only"]),
            comparison(Comparator::LexicographicScore, Reference::BestSoFar),
        )
        .with_documented_default(Value::ClosedVariant(
            archive.insertion_policy.label().into(),
        )),
        field(
            &["restart", "archive", "selection_policy"],
            closed(&[
                "best-score-then-oldest",
                "round-robin-elite",
                "seeded-random-elite",
            ]),
            comparison(Comparator::LexicographicScore, Reference::BestSoFar),
        )
        .with_documented_default(Value::ClosedVariant(
            archive.selection_policy.label().into(),
        )),
    ]
}

fn termination_evidence_fields(defaults: &LnsSearchConfig) -> Vec<LnsConfigFieldSchema> {
    let mut fields = vec![
        field(
            &["termination", "limit"],
            closed(&["deterministic-iterations", "preview-wall-clock"]),
            plain(Zero::Value),
        ),
        field(
            &["termination", "target_score"],
            Kind::Optional {
                value_kind: Box::new(structured_kind("evaluated-score/v1")),
            },
            comparison(
                Comparator::LexicographicScore,
                Reference::ConfiguredThreshold,
            ),
        )
        .with_documented_default(Value::Optional(None))
        .with_constraint_ids(ids(&[Rule::ModelFeasibleTarget])),
        field(
            &["checkpoint", "completed_iterations"],
            Kind::Optional {
                value_kind: Box::new(unsigned(Some(0), None)),
            },
            work(
                LnsConfigUnit::CompletedIterations,
                Event::CompletedIteration,
                Zero::Value,
            ),
        )
        .with_documented_default(Value::Optional(None))
        .with_constraint_ids(ids(&[Rule::CheckpointTruncation])),
        field(
            &EVIDENCE_KIND_PATH,
            closed(&EVIDENCE_KIND_VARIANTS),
            plain(Zero::Value),
        )
        .with_documented_default(Value::ClosedVariant(
            evidence_kind_label(defaults.evidence.kind).into(),
        )),
    ];
    fields.extend(termination_limit_variant_fields());
    fields.extend(evidence_fields(defaults));
    fields
}

fn termination_limit_variant_fields() -> Vec<LnsConfigFieldSchema> {
    let limit_path = path(&["termination", "limit"]);
    let mut fields = Vec::new();
    for (variant, maximum, unit, event) in [
        (
            "deterministic-iterations",
            "max_iterations",
            LnsConfigUnit::CompletedIterations,
            Event::CompletedIteration,
        ),
        (
            "preview-wall-clock",
            "max_milliseconds",
            LnsConfigUnit::WallClockMilliseconds,
            Event::WallClockMillisecond,
        ),
    ] {
        fields.push(
            variant_field(
                &["termination", "limit"],
                variant,
                &["seed"],
                unsigned(Some(0), None),
                plain(Zero::Value),
                variant_selected(&limit_path, variant),
            )
            .with_constraint_ids(ids(&[Rule::VariantActivation])),
        );
        let minimum = (variant == "preview-wall-clock")
            .then_some(LNS_CONFIG_POSITIVE_COUNT_MIN)
            .or(Some(0));
        let mut constraints = ids(&[Rule::ScalarInclusiveRange, Rule::VariantActivation]);
        if variant == "deterministic-iterations" {
            constraints.push(Rule::CheckpointTruncation.id());
        }
        fields.push(
            variant_field(
                &["termination", "limit"],
                variant,
                &[maximum],
                unsigned(minimum, None),
                work(
                    unit,
                    event,
                    if variant == "preview-wall-clock" {
                        Zero::Invalid
                    } else {
                        Zero::Value
                    },
                ),
                variant_selected(&limit_path, variant),
            )
            .with_constraint_ids(constraints),
        );
    }
    fields
}

fn evidence_fields(defaults: &LnsSearchConfig) -> [LnsConfigFieldSchema; 3] {
    [
        numeric_default(
            &["evidence", "max_final_violations"],
            defaults.evidence.max_final_violations,
            unsigned(Some(0), Some(super::super::LNS_CONFIG_COMMON_USIZE_MAX)),
            work(LnsConfigUnit::Count, Event::RetainedRecord, Zero::Disables),
        )
        .with_constraint_ids(ids(&[Rule::PlatformStableCount])),
        numeric_default(
            &["evidence", "max_referenced_payload_bytes_per_visit"],
            defaults.evidence.max_referenced_payload_bytes_per_visit,
            unsigned(Some(0), None),
            work(LnsConfigUnit::Bytes, Event::RetainedRecord, Zero::Value),
        ),
        numeric_default(
            &["evidence", "max_referenced_subjects_per_visit"],
            defaults.evidence.max_referenced_subjects_per_visit,
            unsigned(Some(0), None),
            work(LnsConfigUnit::Count, Event::RetainedRecord, Zero::Value),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{LnsConfigSchema, schema};

    #[test]
    fn static_schema_is_canonical_and_nonempty() {
        let schema = schema().expect("static schema should be internally consistent");

        assert_ne!(schema.fields(), []);
        assert_ne!(schema.constraints(), []);
        let canonical_json = schema
            .canonical_json()
            .expect("static schema should serialize");
        assert_eq!(
            serde_json::from_slice::<LnsConfigSchema>(&canonical_json)
                .expect("canonical schema JSON should deserialize"),
            schema
        );
    }
}
