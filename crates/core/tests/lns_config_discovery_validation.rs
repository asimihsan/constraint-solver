// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Validation/discovery constraint-identity cliff contracts.

#![expect(
    clippy::expect_used,
    reason = "contract fixtures fail loudly at exact validation boundaries"
)]

use std::{collections::BTreeSet, num::NonZeroU32};

use constraint_solver_core::{
    EvaluationStatus, LNS_CONFIG_COMMON_USIZE_MAX, LnsConfigConstraintId, LnsConfigWarning,
    LnsOperatorId, LnsRunLimit, LnsSearchConfig, LnsSearchConfigError, MultiLevelScore,
    OperatorSelectionPolicy, PreLnsOperatorScheduleEntry, ProposalRefinementScheduleEntry,
    ScoreSchema, SegmentedRouletteConfig,
};

fn constraint(value: &str) -> LnsConfigConstraintId {
    LnsConfigConstraintId::new(value)
}

#[test]
fn validation_cliff_edges_report_the_discoverable_constraint_identity() {
    let known = LnsSearchConfig::discovery_schema()
        .expect("schema")
        .constraints()
        .iter()
        .map(|descriptor| descriptor.id.clone())
        .collect::<BTreeSet<_>>();
    for (config, expected) in invalid_cases() {
        let error = config.validate().expect_err("fixture must be invalid");
        assert_eq!(error.constraint_id(), Some(expected.clone()), "{error}");
        assert!(known.contains(&expected));
    }

    let mut checkpoint = LnsSearchConfig::synthetic(9, 10);
    checkpoint.checkpoint.completed_iterations = Some(4);
    let warning = checkpoint.validate().expect("warning is valid").warnings()[0].clone();
    assert_eq!(
        warning,
        LnsConfigWarning::DeterministicCheckpointTruncation {
            checkpoint_iterations: 4,
            max_iterations: 10
        }
    );
    assert_eq!(
        warning.constraint_id(),
        constraint("lns-config/checkpoint-truncation")
    );
}

fn invalid_cases() -> Vec<(LnsSearchConfig, LnsConfigConstraintId)> {
    let scalar = constraint("lns-config/scalar-inclusive-range");
    let mut zero_preview = LnsSearchConfig::synthetic(1, 1);
    zero_preview.termination.limit = LnsRunLimit::PreviewWallClock {
        seed: 1,
        max_milliseconds: 0,
    };
    let mut unsupported_version = LnsSearchConfig::synthetic(1, 1);
    unsupported_version.schema_version += 1;
    let mut minimum = LnsSearchConfig::synthetic(1, 1);
    let mut policy = SegmentedRouletteConfig::robust_default();
    policy.minimum_weight = NonZeroU32::new(policy.initial_weight.get() + 1).expect("nonzero");
    minimum.neighborhood.operator_selection =
        OperatorSelectionPolicy::SegmentedRoulette { config: policy };
    let mut restart = LnsSearchConfig::synthetic(1, 1);
    restart.restart.archive.capacity = 0;
    restart
        .restart
        .archive
        .restart_after_non_improving_iterations = 1;
    let mut draft = LnsSearchConfig::synthetic(1, 1);
    draft
        .pre_lns_operators
        .entries
        .push(PreLnsOperatorScheduleEntry::enabled(
            LnsOperatorId::from("seed:a"),
            3,
            2,
        ));
    let mut duplicate = LnsSearchConfig::synthetic(1, 1);
    let entry = ProposalRefinementScheduleEntry::enabled(LnsOperatorId::from("refine:a"), 1, 1);
    duplicate.proposal_refiners.entries = vec![entry.clone(), entry];
    let mut overflow = LnsSearchConfig::synthetic(1, 1);
    overflow.proposal_refiners.entries = vec![
        ProposalRefinementScheduleEntry::enabled(
            LnsOperatorId::from("refine:a"),
            u64::MAX,
            u64::MAX,
        ),
        ProposalRefinementScheduleEntry::enabled(LnsOperatorId::from("refine:b"), 2, 2),
    ];
    let mut target = LnsSearchConfig::synthetic(1, 1);
    target.termination.target_score = Some(
        MultiLevelScore::from_values(
            ScoreSchema::new("invalid-target", 1, ["hard"]).expect("schema"),
            [0],
        )
        .expect("score")
        .evaluated(EvaluationStatus::ModelInfeasible),
    );
    let mut zero_pre_output = LnsSearchConfig::synthetic(1, 1);
    zero_pre_output
        .pre_lns_operators
        .entries
        .push(PreLnsOperatorScheduleEntry::enabled(
            LnsOperatorId::from("seed:zero"),
            0,
            1,
        ));
    let mut zero_refiner_output = LnsSearchConfig::synthetic(1, 1);
    zero_refiner_output
        .proposal_refiners
        .entries
        .push(ProposalRefinementScheduleEntry::enabled(
            LnsOperatorId::from("refine:zero"),
            0,
            1,
        ));
    vec![
        (zero_preview, scalar.clone()),
        (unsupported_version, scalar),
        (
            minimum,
            constraint("lns-config/minimum-weight-at-most-initial"),
        ),
        (
            restart,
            constraint("lns-config/archive-restart-requires-capacity"),
        ),
        (draft, constraint("lns-config/draft-attempts-cover-outputs")),
        (duplicate, constraint("lns-config/stable-id-unique")),
        (
            overflow,
            constraint("lns-config/refinement-multiplicity-fits-u64"),
        ),
        (target, constraint("lns-config/model-feasible-target")),
        (
            zero_pre_output,
            constraint("lns-config/enabled-output-positive"),
        ),
        (
            zero_refiner_output,
            constraint("lns-config/enabled-output-positive"),
        ),
    ]
}

#[cfg(target_pointer_width = "64")]
#[test]
fn platform_usize_cliff_matches_discovery_constraint() {
    let mut config = LnsSearchConfig::synthetic(1, 1);
    config.memory.repeat_window = usize::try_from(LNS_CONFIG_COMMON_USIZE_MAX + 1).expect("64-bit");
    let error = config.validate().expect_err("oversized count is invalid");
    assert_eq!(
        error,
        LnsSearchConfigError::PlatformCountOutOfRange {
            field: "memory.repeat-window",
            actual: LNS_CONFIG_COMMON_USIZE_MAX + 1,
            maximum: LNS_CONFIG_COMMON_USIZE_MAX,
        }
    );
    assert_eq!(
        error.constraint_id(),
        Some(constraint("lns-config/platform-stable-count"))
    );
}
