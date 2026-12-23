// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Resolved defaults, overrides, units, and work semantics.

use serde::{Deserialize, Serialize};

use crate::{LnsOperatorId, MultiLevelAcceptancePolicyConfig, OperatorSelectionPolicy};

use super::{
    LNS_CONFIG_COMMON_USIZE_MAX, LnsConfigWarning, LnsRunLimit, LnsSearchConfig,
    LnsSearchConfigError, WorkLimitSemantics,
};

/// Closed unit vocabulary for resolved numeric configuration evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigUnit {
    /// Completed LNS iterations.
    CompletedIterations,
    /// Wall-clock milliseconds for non-proof previews.
    WallClockMilliseconds,
    /// Retained records or subjects.
    Count,
    /// Serialized payload bytes.
    Bytes,
    /// Reserved operator draft attempts.
    DraftAttempts,
}

/// Closed reset scope for resolved numeric configuration evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsConfigResetScope {
    /// One value spans the complete run.
    PerRun,
    /// A value resets for every named operator visit.
    PerNamedVisit,
    /// A value resets for every exact refiner input.
    PerNamedInput,
}

/// Default, override, and effective numeric configuration evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResolvedConfigNumber {
    /// Stable solver-owned field name.
    pub field: String,
    /// Documented profile default when one exists.
    pub default_value: Option<u64>,
    /// Non-default configured value, if this POD overrides the default.
    pub explicit_override: Option<u64>,
    /// Effective value after disable/truncation semantics.
    pub effective_value: u64,
    /// Typed unit.
    pub unit: LnsConfigUnit,
    /// Exact reset scope.
    pub reset_scope: LnsConfigResetScope,
    /// Whether the declared maximum includes its boundary.
    pub inclusive: bool,
    /// Whether zero disables this behavior.
    pub zero_disables: bool,
}

/// Resolved evidence for one enabled/disabled schedule entry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResolvedOperatorScheduleEvidence {
    /// Stable registry join key.
    pub operator_id: LnsOperatorId,
    /// Whether this entry is invoked.
    pub enabled: bool,
    /// Role-specific retained-output maximum and disable semantics.
    pub retained_output: ResolvedConfigNumber,
    /// Reserved draft-attempt maximum and exact reset scope.
    pub draft_attempts: ResolvedConfigNumber,
    /// Inclusive and disabled-entry semantics.
    pub semantics: WorkLimitSemantics,
}

/// Configured and effective history length for trajectory acceptance.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResolvedAcceptanceHistoryEvidence {
    /// Default history for the default greedy policy; no history is used.
    pub default_value: Option<u64>,
    /// History explicitly configured by a late-acceptance variant.
    pub configured_value: Option<u64>,
    /// Non-default configured history, when present.
    pub explicit_override: Option<u64>,
    /// Effective history used by the selected policy.
    pub effective_value: Option<u64>,
}

/// Resolved generic search-config evidence for downstream root envelopes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResolvedLnsSearchConfigEvidence {
    /// Canonical config schema version.
    pub schema_version: u32,
    /// SHA-256 over canonical JSON bytes.
    pub sha256_hex: String,
    /// Whether this config can claim deterministic trajectory completion.
    pub deterministic_trajectory: bool,
    /// Typed unit for the primary run limit.
    pub termination_unit: LnsConfigUnit,
    /// Generic numeric fields with defaults, overrides, units, and semantics.
    pub numbers: Vec<ResolvedConfigNumber>,
    /// Acceptance-history resolution without zero-to-one normalization.
    pub acceptance_history: ResolvedAcceptanceHistoryEvidence,
    /// Ordered pre-LNS entries.
    pub pre_lns_operators: Vec<ResolvedOperatorScheduleEvidence>,
    /// Ordered proposal-refinement entries.
    pub proposal_refiners: Vec<ResolvedOperatorScheduleEvidence>,
    /// Validation warnings retained as typed evidence.
    pub warnings: Vec<LnsConfigWarning>,
}

pub(super) fn resolved_evidence(
    config: &LnsSearchConfig,
    sha256_hex: &str,
    warnings: &[LnsConfigWarning],
) -> Result<ResolvedLnsSearchConfigEvidence, LnsSearchConfigError> {
    let (deterministic_trajectory, termination_unit) = match config.termination.limit {
        LnsRunLimit::DeterministicIterations { .. } => (true, LnsConfigUnit::CompletedIterations),
        LnsRunLimit::PreviewWallClock { .. } => (false, LnsConfigUnit::WallClockMilliseconds),
    };
    Ok(ResolvedLnsSearchConfigEvidence {
        schema_version: config.schema_version,
        sha256_hex: sha256_hex.to_owned(),
        deterministic_trajectory,
        termination_unit,
        numbers: resolved_numbers(config)?,
        acceptance_history: acceptance_history(config)?,
        pre_lns_operators: config
            .pre_lns_operators
            .entries
            .iter()
            .map(|entry| ResolvedOperatorScheduleEvidence {
                operator_id: entry.operator_id.clone(),
                enabled: entry.enabled,
                retained_output: role_number(
                    "pre-lns.max-drafts-per-visit",
                    entry.enabled,
                    entry.max_drafts_per_visit,
                    LnsConfigUnit::Count,
                    LnsConfigResetScope::PerNamedVisit,
                ),
                draft_attempts: role_number(
                    "pre-lns.max-draft-attempts-per-invocation",
                    entry.enabled,
                    entry.max_draft_attempts_per_invocation,
                    LnsConfigUnit::DraftAttempts,
                    LnsConfigResetScope::PerNamedVisit,
                ),
                semantics: WorkLimitSemantics::default(),
            })
            .collect(),
        proposal_refiners: config
            .proposal_refiners
            .entries
            .iter()
            .map(|entry| ResolvedOperatorScheduleEvidence {
                operator_id: entry.operator_id.clone(),
                enabled: entry.enabled,
                retained_output: role_number(
                    "proposal-refinement.max-outputs-per-input",
                    entry.enabled,
                    entry.max_outputs_per_input,
                    LnsConfigUnit::Count,
                    LnsConfigResetScope::PerNamedInput,
                ),
                draft_attempts: role_number(
                    "proposal-refinement.max-draft-attempts-per-invocation",
                    entry.enabled,
                    entry.max_draft_attempts_per_invocation,
                    LnsConfigUnit::DraftAttempts,
                    LnsConfigResetScope::PerNamedInput,
                ),
                semantics: WorkLimitSemantics::default(),
            })
            .collect(),
        warnings: warnings.to_vec(),
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "the exhaustive flat projection keeps every numeric policy field and its semantics auditable together"
)]
fn resolved_numbers(
    config: &LnsSearchConfig,
) -> Result<Vec<ResolvedConfigNumber>, LnsSearchConfigError> {
    let defaults = LnsSearchConfig::synthetic(0, 0);
    let mut numbers = Vec::new();
    match config.termination.limit {
        LnsRunLimit::DeterministicIterations { max_iterations, .. } => numbers.push(number(
            "termination.max-iterations",
            None,
            max_iterations,
            LnsConfigUnit::CompletedIterations,
            false,
        )),
        LnsRunLimit::PreviewWallClock {
            max_milliseconds, ..
        } => numbers.push(number(
            "termination.max-milliseconds",
            None,
            max_milliseconds,
            LnsConfigUnit::WallClockMilliseconds,
            false,
        )),
    }
    numbers.extend([
        number(
            "evidence.max-final-violations",
            Some(defaults.evidence.max_final_violations),
            config.evidence.max_final_violations,
            LnsConfigUnit::Count,
            true,
        ),
        number(
            "evidence.max-referenced-payload-bytes-per-visit",
            Some(defaults.evidence.max_referenced_payload_bytes_per_visit),
            config.evidence.max_referenced_payload_bytes_per_visit,
            LnsConfigUnit::Bytes,
            false,
        ),
        number(
            "evidence.max-referenced-subjects-per-visit",
            Some(defaults.evidence.max_referenced_subjects_per_visit),
            config.evidence.max_referenced_subjects_per_visit,
            LnsConfigUnit::Count,
            false,
        ),
        number(
            "memory.repeat-window",
            Some(to_u64(
                "memory.repeat-window",
                defaults.memory.repeat_window,
            )?),
            to_u64("memory.repeat-window", config.memory.repeat_window)?,
            LnsConfigUnit::Count,
            true,
        ),
        number(
            "memory.tabu-tenure",
            Some(defaults.memory.tabu_tenure),
            config.memory.tabu_tenure,
            LnsConfigUnit::CompletedIterations,
            true,
        ),
        number(
            "archive.capacity",
            Some(to_u64(
                "archive.capacity",
                defaults.restart.archive.capacity,
            )?),
            to_u64("archive.capacity", config.restart.archive.capacity)?,
            LnsConfigUnit::Count,
            true,
        ),
        number(
            "archive.restart-after-non-improving-iterations",
            Some(
                defaults
                    .restart
                    .archive
                    .restart_after_non_improving_iterations,
            ),
            config
                .restart
                .archive
                .restart_after_non_improving_iterations,
            LnsConfigUnit::CompletedIterations,
            true,
        ),
        number(
            "neighborhood.phase-exploration.startup-iterations",
            Some(defaults.neighborhood.phase_exploration.startup_iterations),
            config.neighborhood.phase_exploration.startup_iterations,
            LnsConfigUnit::CompletedIterations,
            true,
        ),
        number(
            "neighborhood.phase-exploration.restart-iterations",
            Some(defaults.neighborhood.phase_exploration.restart_iterations),
            config.neighborhood.phase_exploration.restart_iterations,
            LnsConfigUnit::CompletedIterations,
            true,
        ),
        number(
            "neighborhood.phase-exploration.max-sequence-depth",
            Some(u64::from(
                defaults.neighborhood.phase_exploration.max_sequence_depth,
            )),
            u64::from(config.neighborhood.phase_exploration.max_sequence_depth),
            LnsConfigUnit::Count,
            false,
        ),
        number(
            "neighborhood.phase-exploration.operator-repeat-attempts",
            Some(u64::from(
                defaults
                    .neighborhood
                    .phase_exploration
                    .operator_repeat_attempts,
            )),
            u64::from(
                config
                    .neighborhood
                    .phase_exploration
                    .operator_repeat_attempts,
            ),
            LnsConfigUnit::Count,
            false,
        ),
    ]);
    if let Some(checkpoint) = config.checkpoint.completed_iterations {
        numbers.push(number(
            "checkpoint.completed-iterations",
            None,
            checkpoint,
            LnsConfigUnit::CompletedIterations,
            true,
        ));
    }
    if let OperatorSelectionPolicy::SegmentedRoulette { config: policy } =
        config.neighborhood.operator_selection
    {
        numbers.extend([
            number(
                "segmented-roulette.segment-length",
                None,
                policy.segment_length.get(),
                LnsConfigUnit::CompletedIterations,
                false,
            ),
            number(
                "segmented-roulette.initial-weight",
                None,
                u64::from(std::num::NonZeroU64::from(policy.initial_weight)),
                LnsConfigUnit::Count,
                false,
            ),
            number(
                "segmented-roulette.minimum-weight",
                None,
                u64::from(std::num::NonZeroU64::from(policy.minimum_weight)),
                LnsConfigUnit::Count,
                false,
            ),
            number(
                "segmented-roulette.decay-per-mille",
                None,
                u64::from(policy.decay_per_mille),
                LnsConfigUnit::Count,
                false,
            ),
            number(
                "segmented-roulette.minimum-probability-per-mille",
                None,
                u64::from(policy.minimum_probability_per_mille),
                LnsConfigUnit::Count,
                true,
            ),
            number(
                "segmented-roulette.quality-importance-per-mille",
                None,
                u64::from(policy.quality_importance_per_mille),
                LnsConfigUnit::Count,
                true,
            ),
            number(
                "segmented-roulette.reliability-importance-per-mille",
                None,
                u64::from(policy.reliability_importance_per_mille),
                LnsConfigUnit::Count,
                true,
            ),
        ]);
    }
    Ok(numbers)
}

fn acceptance_history(
    config: &LnsSearchConfig,
) -> Result<ResolvedAcceptanceHistoryEvidence, LnsSearchConfigError> {
    let configured_value = match config.trajectory.acceptance {
        MultiLevelAcceptancePolicyConfig::Late { history_len } => Some(to_u64(
            "trajectory.acceptance.late-history-length",
            history_len,
        )?),
        MultiLevelAcceptancePolicyConfig::Greedy | MultiLevelAcceptancePolicyConfig::NotWorse => {
            None
        }
    };
    Ok(ResolvedAcceptanceHistoryEvidence {
        default_value: None,
        configured_value,
        explicit_override: configured_value,
        effective_value: configured_value,
    })
}

fn number(
    field: &str,
    default_value: Option<u64>,
    effective_value: u64,
    unit: LnsConfigUnit,
    zero_disables: bool,
) -> ResolvedConfigNumber {
    ResolvedConfigNumber {
        field: field.to_owned(),
        default_value,
        explicit_override: default_value
            .filter(|default| *default != effective_value)
            .map(|_| effective_value),
        effective_value,
        unit,
        reset_scope: LnsConfigResetScope::PerRun,
        inclusive: true,
        zero_disables,
    }
}

fn role_number(
    field: &str,
    enabled: bool,
    configured: u64,
    unit: LnsConfigUnit,
    reset_scope: LnsConfigResetScope,
) -> ResolvedConfigNumber {
    ResolvedConfigNumber {
        field: field.to_owned(),
        default_value: Some(0),
        explicit_override: enabled.then_some(configured),
        effective_value: effective(enabled, configured),
        unit,
        reset_scope,
        inclusive: true,
        zero_disables: true,
    }
}

const fn effective(enabled: bool, configured: u64) -> u64 {
    if enabled { configured } else { 0 }
}

fn to_u64(field: &'static str, value: usize) -> Result<u64, LnsSearchConfigError> {
    let actual =
        u64::try_from(value).map_err(|_error| LnsSearchConfigError::PlatformCountOutOfRange {
            field,
            actual: u64::MAX,
            maximum: LNS_CONFIG_COMMON_USIZE_MAX,
        })?;
    if actual > LNS_CONFIG_COMMON_USIZE_MAX {
        return Err(LnsSearchConfigError::PlatformCountOutOfRange {
            field,
            actual,
            maximum: LNS_CONFIG_COMMON_USIZE_MAX,
        });
    }
    Ok(actual)
}
