// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Shared executable constraints for canonical LNS configuration.

#[path = "rules/descriptors.rs"]
mod descriptors;
#[path = "rules/dirichlet_ts.rs"]
mod dirichlet_ts;
#[path = "rules/ucb.rs"]
mod ucb;

use std::collections::BTreeSet;

use crate::{
    EvaluationStatus, LnsOperatorId, MultiLevelAcceptancePolicyConfig,
    OperatorSelectionPolicyConfig,
};

use super::{
    LNS_SEARCH_CONFIG_SCHEMA_VERSION, LnsConfigConstraintDescriptor, LnsConfigConstraintId,
    LnsConfigWarning, LnsRunLimit, LnsSearchConfig, LnsSearchConfigError,
};

pub(super) use descriptors::{LnsConfigRule, constraint_descriptors};
pub(super) use dirichlet_ts::{
    LNS_CONFIG_DIRICHLET_TS_COLD_START_MIN_PULLS_MAX,
    LNS_CONFIG_DIRICHLET_TS_DECAY_HALF_LIFE_DECISIONS_MAX,
};
pub(super) use ucb::{
    LNS_CONFIG_UCB_COEFFICIENT_PPM_MAX, LNS_CONFIG_UCB_COLD_START_MIN_PULLS_MAX,
    LNS_CONFIG_UCB_DECAY_HALF_LIFE_DECISIONS_MAX, LNS_CONFIG_UCB_EPSILON_FLOOR_PER_MILLE_MAX,
};

pub(super) fn canonical_constraint_descriptor(
    id: &LnsConfigConstraintId,
) -> Option<LnsConfigConstraintDescriptor> {
    descriptors::canonical_constraint_descriptor(id)
}

/// Largest serialized platform-sized count shared by native and wasm32.
pub const LNS_CONFIG_COMMON_USIZE_MAX: u64 = 0xFFFF_FFFF;
/// Inclusive lower bound for configuration counts that must be positive.
pub(super) const LNS_CONFIG_POSITIVE_COUNT_MIN: u64 = 1;
/// Inclusive upper bound for per-mille configuration values.
pub(super) const LNS_CONFIG_PER_MILLE_MAX: u16 = 1_000;

pub(super) fn error_constraint_id(error: &LnsSearchConfigError) -> Option<LnsConfigConstraintId> {
    error_rule(error).map(LnsConfigRule::id)
}

pub(super) fn warning_constraint_id(warning: &LnsConfigWarning) -> LnsConfigConstraintId {
    match warning {
        LnsConfigWarning::DeterministicCheckpointTruncation { .. } => {
            LnsConfigRule::CheckpointTruncation.id()
        }
    }
}

const fn error_rule(error: &LnsSearchConfigError) -> Option<LnsConfigRule> {
    match error {
        LnsSearchConfigError::UnsupportedVersion { .. }
        | LnsSearchConfigError::ZeroPreviewDuration
        | LnsSearchConfigError::ZeroPolicyCount { .. }
        | LnsSearchConfigError::ZeroLateAcceptanceHistory
        | LnsSearchConfigError::InvalidPerMille { .. }
        | LnsSearchConfigError::UcbCoefficientOutOfRange { .. }
        | LnsSearchConfigError::UcbColdStartMinPullsOutOfRange { .. }
        | LnsSearchConfigError::UcbDecayHalfLifeOutOfRange { .. }
        | LnsSearchConfigError::UcbEpsilonFloorOutOfRange { .. }
        | LnsSearchConfigError::DirichletTsColdStartMinPullsOutOfRange { .. }
        | LnsSearchConfigError::DirichletTsDecayHalfLifeOutOfRange { .. } => {
            Some(LnsConfigRule::ScalarInclusiveRange)
        }
        LnsSearchConfigError::ZeroOutputMaximum { .. } => {
            Some(LnsConfigRule::EnabledOutputPositive)
        }
        LnsSearchConfigError::EmptyOperatorId { .. } => Some(LnsConfigRule::StableIdNonEmpty),
        LnsSearchConfigError::DuplicateOperatorId { .. } => Some(LnsConfigRule::StableIdUnique),
        LnsSearchConfigError::InsufficientDraftAttempts { .. } => {
            Some(LnsConfigRule::DraftAttemptsCoverOutputs)
        }
        LnsSearchConfigError::RefinementMultiplicityOverflow { .. } => {
            Some(LnsConfigRule::RefinementMultiplicityFitsU64)
        }
        LnsSearchConfigError::RestartWithoutArchive => {
            Some(LnsConfigRule::ArchiveRestartRequiresCapacity)
        }
        LnsSearchConfigError::InvalidTargetScore => Some(LnsConfigRule::ModelFeasibleTarget),
        LnsSearchConfigError::PlatformCountOutOfRange { .. } => {
            Some(LnsConfigRule::PlatformStableCount)
        }
        LnsSearchConfigError::MinimumWeightExceedsInitial => {
            Some(LnsConfigRule::MinimumWeightAtMostInitial)
        }
        LnsSearchConfigError::CanonicalSerialization { .. }
        | LnsSearchConfigError::PreviewOnlyLimit => None,
    }
}

fn violation(rule: LnsConfigRule, error: LnsSearchConfigError) -> LnsSearchConfigError {
    debug_assert_eq!(
        error_rule(&error),
        Some(rule),
        "every validation error must retain its authoritative constraint identity"
    );
    error
}

/// Applies every executable configuration constraint in stable diagnostic order.
pub(super) fn validate(
    config: &LnsSearchConfig,
) -> Result<Vec<LnsConfigWarning>, LnsSearchConfigError> {
    validate_schema_version(config.schema_version)?;
    validate_pre_lns(config)?;
    validate_refiners(config)?;
    validate_neighborhood_policy(config)?;
    validate_platform_counts(config)?;
    validate_acceptance(config)?;
    validate_archive_restart(config)?;
    validate_preview_duration(config)?;
    validate_target(config)?;
    Ok(checkpoint_warnings(config))
}

fn validate_schema_version(actual: u32) -> Result<(), LnsSearchConfigError> {
    if actual != LNS_SEARCH_CONFIG_SCHEMA_VERSION {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::UnsupportedVersion {
                expected: LNS_SEARCH_CONFIG_SCHEMA_VERSION,
                actual,
            },
        ));
    }
    Ok(())
}

fn validate_neighborhood_policy(config: &LnsSearchConfig) -> Result<(), LnsSearchConfigError> {
    nonzero_policy_count(
        "neighborhood.phase-exploration.max-sequence-depth",
        u64::from(config.neighborhood.phase_exploration.max_sequence_depth),
    )?;
    nonzero_policy_count(
        "neighborhood.phase-exploration.operator-repeat-attempts",
        u64::from(
            config
                .neighborhood
                .phase_exploration
                .operator_repeat_attempts,
        ),
    )?;

    match config.neighborhood.operator_selection.policy_config() {
        OperatorSelectionPolicyConfig::Segmented(policy) => validate_segmented_policy(policy),
        OperatorSelectionPolicyConfig::Ucb(policy) => ucb::validate_ucb_policy(policy),
        OperatorSelectionPolicyConfig::DirichletTs(policy) => {
            dirichlet_ts::validate_dirichlet_ts_policy(policy)
        }
        OperatorSelectionPolicyConfig::None => Ok(()),
    }
}

fn validate_segmented_policy(
    policy: crate::SegmentedRouletteConfig,
) -> Result<(), LnsSearchConfigError> {
    for (field, value) in [
        ("segmented-roulette.decay-per-mille", policy.decay_per_mille),
        (
            "segmented-roulette.minimum-probability-per-mille",
            policy.minimum_probability_per_mille,
        ),
        (
            "segmented-roulette.quality-importance-per-mille",
            policy.quality_importance_per_mille,
        ),
        (
            "segmented-roulette.reliability-importance-per-mille",
            policy.reliability_importance_per_mille,
        ),
    ] {
        per_mille(field, value)?;
    }
    if policy.minimum_weight > policy.initial_weight {
        return Err(violation(
            LnsConfigRule::MinimumWeightAtMostInitial,
            LnsSearchConfigError::MinimumWeightExceedsInitial,
        ));
    }
    Ok(())
}

fn nonzero_policy_count(field: &'static str, value: u64) -> Result<(), LnsSearchConfigError> {
    if value < LNS_CONFIG_POSITIVE_COUNT_MIN {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::ZeroPolicyCount { field },
        ));
    }
    Ok(())
}

fn per_mille(field: &'static str, value: u16) -> Result<(), LnsSearchConfigError> {
    if value > LNS_CONFIG_PER_MILLE_MAX {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::InvalidPerMille { field, value },
        ));
    }
    Ok(())
}

fn validate_platform_counts(config: &LnsSearchConfig) -> Result<(), LnsSearchConfigError> {
    evidence_violation_limit(config.evidence.max_final_violations)?;
    for (field, value) in [
        ("memory.repeat-window", config.memory.repeat_window),
        ("archive.capacity", config.restart.archive.capacity),
    ] {
        platform_count(field, value)?;
    }
    if let MultiLevelAcceptancePolicyConfig::Late { history_len } = config.trajectory.acceptance {
        platform_count("trajectory.acceptance.late-history-length", history_len)?;
    }
    Ok(())
}

pub(super) fn evidence_violation_limit(actual: u64) -> Result<usize, LnsSearchConfigError> {
    if actual <= LNS_CONFIG_COMMON_USIZE_MAX
        && let Ok(limit) = usize::try_from(actual)
    {
        return Ok(limit);
    }
    Err(violation(
        LnsConfigRule::PlatformStableCount,
        LnsSearchConfigError::PlatformCountOutOfRange {
            field: "evidence.max-final-violations",
            actual,
            maximum: LNS_CONFIG_COMMON_USIZE_MAX,
        },
    ))
}

pub(super) fn platform_count(
    field: &'static str,
    value: usize,
) -> Result<(), LnsSearchConfigError> {
    let common_maximum = usize::try_from(LNS_CONFIG_COMMON_USIZE_MAX).unwrap_or(usize::MAX);
    if value > common_maximum {
        return Err(violation(
            LnsConfigRule::PlatformStableCount,
            LnsSearchConfigError::PlatformCountOutOfRange {
                field,
                actual: u64::try_from(value).unwrap_or(u64::MAX),
                maximum: LNS_CONFIG_COMMON_USIZE_MAX,
            },
        ));
    }
    Ok(())
}

fn validate_acceptance(config: &LnsSearchConfig) -> Result<(), LnsSearchConfigError> {
    if matches!(
        config.trajectory.acceptance,
        MultiLevelAcceptancePolicyConfig::Late { history_len: 0 }
    ) {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::ZeroLateAcceptanceHistory,
        ));
    }
    Ok(())
}

fn validate_archive_restart(config: &LnsSearchConfig) -> Result<(), LnsSearchConfigError> {
    if config.restart.archive.capacity == 0
        && config
            .restart
            .archive
            .restart_after_non_improving_iterations
            > 0
    {
        return Err(violation(
            LnsConfigRule::ArchiveRestartRequiresCapacity,
            LnsSearchConfigError::RestartWithoutArchive,
        ));
    }
    Ok(())
}

fn validate_preview_duration(config: &LnsSearchConfig) -> Result<(), LnsSearchConfigError> {
    if matches!(
        config.termination.limit,
        LnsRunLimit::PreviewWallClock {
            max_milliseconds: 0,
            ..
        }
    ) {
        return Err(violation(
            LnsConfigRule::ScalarInclusiveRange,
            LnsSearchConfigError::ZeroPreviewDuration,
        ));
    }
    Ok(())
}

fn validate_target(config: &LnsSearchConfig) -> Result<(), LnsSearchConfigError> {
    if config
        .termination
        .target_score
        .as_ref()
        .is_some_and(|score| score.status != EvaluationStatus::ModelFeasible)
    {
        return Err(violation(
            LnsConfigRule::ModelFeasibleTarget,
            LnsSearchConfigError::InvalidTargetScore,
        ));
    }
    Ok(())
}

fn validate_pre_lns(config: &LnsSearchConfig) -> Result<(), LnsSearchConfigError> {
    let mut ids = BTreeSet::new();
    for entry in &config.pre_lns_operators.entries {
        validate_entry(
            "pre-lns",
            &entry.operator_id,
            entry.enabled,
            entry.max_drafts_per_visit,
            entry.max_draft_attempts_per_invocation,
            &mut ids,
        )?;
    }
    Ok(())
}

fn validate_refiners(config: &LnsSearchConfig) -> Result<(), LnsSearchConfigError> {
    let mut ids = BTreeSet::new();
    let mut composed = 1_u64;
    for entry in &config.proposal_refiners.entries {
        validate_entry(
            "proposal-refinement",
            &entry.operator_id,
            entry.enabled,
            entry.max_outputs_per_input,
            entry.max_draft_attempts_per_invocation,
            &mut ids,
        )?;
        if entry.enabled {
            composed = composed
                .checked_mul(entry.max_outputs_per_input)
                .ok_or_else(|| {
                    violation(
                        LnsConfigRule::RefinementMultiplicityFitsU64,
                        LnsSearchConfigError::RefinementMultiplicityOverflow {
                            operator_id: entry.operator_id.clone(),
                        },
                    )
                })?;
        }
    }
    Ok(())
}

pub(super) fn validate_entry(
    role: &'static str,
    id: &LnsOperatorId,
    enabled: bool,
    outputs: u64,
    attempts: u64,
    ids: &mut BTreeSet<LnsOperatorId>,
) -> Result<(), LnsSearchConfigError> {
    if id.as_str().trim().is_empty() {
        return Err(violation(
            LnsConfigRule::StableIdNonEmpty,
            LnsSearchConfigError::EmptyOperatorId { role },
        ));
    }
    if !ids.insert(id.clone()) {
        return Err(violation(
            LnsConfigRule::StableIdUnique,
            LnsSearchConfigError::DuplicateOperatorId {
                role,
                operator_id: id.clone(),
            },
        ));
    }
    if enabled && outputs == 0 {
        return Err(violation(
            LnsConfigRule::EnabledOutputPositive,
            LnsSearchConfigError::ZeroOutputMaximum {
                role,
                operator_id: id.clone(),
            },
        ));
    }
    if enabled && attempts < outputs {
        return Err(violation(
            LnsConfigRule::DraftAttemptsCoverOutputs,
            LnsSearchConfigError::InsufficientDraftAttempts {
                role,
                operator_id: id.clone(),
                attempts,
                outputs,
            },
        ));
    }
    Ok(())
}

fn checkpoint_warnings(config: &LnsSearchConfig) -> Vec<LnsConfigWarning> {
    let LnsRunLimit::DeterministicIterations { max_iterations, .. } = config.termination.limit
    else {
        return Vec::new();
    };
    config
        .checkpoint
        .completed_iterations
        .filter(|checkpoint| *checkpoint < max_iterations)
        .map(
            |checkpoint_iterations| LnsConfigWarning::DeterministicCheckpointTruncation {
                checkpoint_iterations,
                max_iterations,
            },
        )
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_registry_has_one_unique_identity_per_rule() {
        let descriptors = constraint_descriptors();
        let ids = descriptors
            .iter()
            .map(|descriptor| descriptor.id.clone())
            .collect::<BTreeSet<_>>();

        assert_eq!(descriptors.len(), 13);
        assert_eq!(ids.len(), descriptors.len());
        assert!(
            descriptors
                .iter()
                .all(|descriptor| !descriptor.description.is_empty())
        );
    }

    #[test]
    fn executable_errors_and_warnings_expose_registry_identities() {
        let mut invalid = LnsSearchConfig::synthetic(1, 10);
        invalid.restart.archive.capacity = 0;
        invalid
            .restart
            .archive
            .restart_after_non_improving_iterations = 1;
        let Err(error) = validate(&invalid) else {
            panic!("archive-backed restart without capacity must fail");
        };
        assert_eq!(
            error.constraint_id(),
            Some(LnsConfigRule::ArchiveRestartRequiresCapacity.id())
        );

        let mut checkpointed = LnsSearchConfig::synthetic(1, 10);
        checkpointed.checkpoint.completed_iterations = Some(4);
        let Ok(warnings) = validate(&checkpointed) else {
            panic!("checkpoint truncation must remain a warning");
        };
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings[0].constraint_id(),
            LnsConfigRule::CheckpointTruncation.id()
        );
    }

    #[test]
    fn runtime_and_serialization_failures_are_not_authoring_constraints() {
        let serialization = LnsSearchConfigError::CanonicalSerialization {
            message: "fixture".to_owned(),
        };
        assert_eq!(serialization.constraint_id(), None);
        assert_eq!(LnsSearchConfigError::PreviewOnlyLimit.constraint_id(), None);
    }
}
