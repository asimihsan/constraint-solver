// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Canonical serialized configuration for generic LNS search policy.

#[path = "config/discovery.rs"]
mod discovery;
#[path = "config/evidence.rs"]
mod evidence;
#[path = "config/rules.rs"]
mod rules;
#[path = "config/schedule.rs"]
mod schedule;
#[path = "config/validation.rs"]
mod validation;

use serde::{Deserialize, Serialize};

use crate::{
    EvaluatedScore, MultiLevelAcceptancePolicyConfig, OperatorSelectionDebugMode,
    OperatorSelectionPolicy, SearchBudget,
};

use super::{
    LnsArchiveOptions, LnsExplorationConfig, LnsFinalStatePolicy, LnsMemoryOptions, LnsOptions,
};

pub use constraint_solver_model::LnsEvidencePolicyConfig;

pub use discovery::{
    LNS_CONFIG_DISCOVERY_SCHEMA_VERSION, LnsConfigActivationCondition, LnsConfigApplicability,
    LnsConfigComparator, LnsConfigComparisonReference, LnsConfigConstraintDescriptor,
    LnsConfigConstraintId, LnsConfigConstraintKind, LnsConfigConstraintOperand,
    LnsConfigConstraintOperandRole, LnsConfigConstraintOperandScope, LnsConfigCountedEvent,
    LnsConfigDiscoveryError, LnsConfigFieldSchema, LnsConfigFieldSemantics, LnsConfigPath,
    LnsConfigPathSegment, LnsConfigRuntimeContext, LnsConfigRuntimeResolution, LnsConfigSchema,
    LnsConfigSchemaKind, LnsConfigScoreLevelValue, LnsConfigStructuredTypeId, LnsConfigValue,
    LnsConfigZeroSemantics, ResolvedLnsConfigDiscovery, ResolvedLnsConfigOccurrence,
};
pub use evidence::{
    LnsConfigResetScope, LnsConfigUnit, ResolvedAcceptanceHistoryEvidence, ResolvedConfigNumber,
    ResolvedLnsSearchConfigEvidence, ResolvedOperatorScheduleEvidence,
};
pub use rules::LNS_CONFIG_COMMON_USIZE_MAX;
pub use schedule::{
    PreLnsDraftAttemptResetScope, PreLnsOperatorScheduleConfig, PreLnsOperatorScheduleEntry,
    PreLnsOutcomeAction, PreLnsOutcomePolicy, ProposalRefinementDraftAttemptResetScope,
    ProposalRefinementOutcomeAction, ProposalRefinementOutcomePolicy,
    ProposalRefinementScheduleConfig, ProposalRefinementScheduleEntry, WorkLimitSemantics,
};
pub use validation::{LnsConfigWarning, LnsSearchConfigError, ValidatedLnsSearchConfig};

/// Schema version for [`LnsSearchConfig`] canonical JSON and SHA-256 identity.
pub const LNS_SEARCH_CONFIG_SCHEMA_VERSION: u32 = 1;

/// Neighborhood-phase and operator-selection policy.
///
/// [`ValidatedLnsSearchConfig::operator_selector`] binds the serialized
/// selection policy and debug mode to a runtime selector before slots are
/// registered. Phase exploration is consumed directly by orchestration.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsNeighborhoodPolicyConfig {
    /// Startup/restart sequence exploration used by the LNS orchestrator.
    pub phase_exploration: LnsExplorationConfig,
    /// Generic operator portfolio selection policy.
    pub operator_selection: OperatorSelectionPolicy,
    /// Explicit deterministic debug override.
    pub debug_mode: OperatorSelectionDebugMode,
}

impl Default for LnsNeighborhoodPolicyConfig {
    fn default() -> Self {
        Self {
            phase_exploration: LnsExplorationConfig::disabled(),
            operator_selection: OperatorSelectionPolicy::robust_default(),
            debug_mode: OperatorSelectionDebugMode::None,
        }
    }
}

/// Candidate trajectory acceptance and final-state selection policy.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsTrajectoryConfig {
    /// Candidate acceptance policy.
    pub acceptance: MultiLevelAcceptancePolicyConfig,
    /// Mutable state installed when the run returns.
    pub final_state_policy: LnsFinalStatePolicy,
}

impl Default for LnsTrajectoryConfig {
    fn default() -> Self {
        Self {
            acceptance: MultiLevelAcceptancePolicyConfig::default(),
            final_state_policy: LnsFinalStatePolicy::LastAccepted,
        }
    }
}

/// Complete-state archive and restart policy.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsRestartArchiveConfig {
    /// Bounded complete-state archive.
    pub archive: LnsArchiveOptions,
}

/// Closed termination limit separating deterministic work from previews.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsRunLimit {
    /// Exact completed LNS-iteration horizon.
    DeterministicIterations {
        /// Solver RNG seed.
        seed: u64,
        /// Inclusive scheduling horizon in completed iteration attempts.
        max_iterations: u64,
    },
    /// Wall-clock preview/CLI allowance, not a reproducible trajectory proof.
    PreviewWallClock {
        /// Solver RNG seed.
        seed: u64,
        /// Inclusive preview duration in milliseconds.
        max_milliseconds: u64,
    },
}

/// Run termination policy.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsTerminationConfig {
    /// Primary deterministic or preview-only limit.
    pub limit: LnsRunLimit,
    /// Optional model-feasible multi-level target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_score: Option<EvaluatedScore>,
}

/// Prefix checkpoint policy, separate from the full scheduling horizon.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsCheckpointConfig {
    /// Completed-iteration prefix length; `None` runs the full horizon.
    pub completed_iterations: Option<u64>,
}

/// Canonical solver-owned serialized authority for generic LNS policy.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsSearchConfig {
    /// Canonical configuration schema version.
    pub schema_version: u32,
    /// Neighborhood and operator-selection policy.
    pub neighborhood: LnsNeighborhoodPolicyConfig,
    /// Acceptance and final trajectory policy.
    pub trajectory: LnsTrajectoryConfig,
    /// Candidate memory and initial tabu policy.
    pub memory: LnsMemoryOptions,
    /// Complete-state archive and restart policy.
    pub restart: LnsRestartArchiveConfig,
    /// Termination horizon and target.
    pub termination: LnsTerminationConfig,
    /// Optional exact-prefix checkpoint.
    pub checkpoint: LnsCheckpointConfig,
    /// Evidence retention and reference bounds.
    pub evidence: LnsEvidencePolicyConfig,
    /// Ordered caller-defined pre-LNS role schedule.
    pub pre_lns_operators: PreLnsOperatorScheduleConfig,
    /// Ordered caller-defined proposal-refinement schedule.
    pub proposal_refiners: ProposalRefinementScheduleConfig,
}

impl LnsSearchConfig {
    /// Returns the static, versioned authoring schema for every generic LNS knob.
    pub fn discovery_schema() -> Result<LnsConfigSchema, LnsConfigDiscoveryError> {
        discovery::schema()
    }

    /// Creates the canonical configuration preserving `LnsOptions::synthetic` behavior.
    #[must_use]
    pub fn synthetic(seed: u64, max_iterations: u64) -> Self {
        Self {
            schema_version: LNS_SEARCH_CONFIG_SCHEMA_VERSION,
            neighborhood: LnsNeighborhoodPolicyConfig::default(),
            trajectory: LnsTrajectoryConfig::default(),
            memory: LnsMemoryOptions::disabled(),
            restart: LnsRestartArchiveConfig::default(),
            termination: LnsTerminationConfig {
                limit: LnsRunLimit::DeterministicIterations {
                    seed,
                    max_iterations,
                },
                target_score: None,
            },
            checkpoint: LnsCheckpointConfig::default(),
            evidence: LnsEvidencePolicyConfig::default(),
            pre_lns_operators: PreLnsOperatorScheduleConfig::default(),
            proposal_refiners: ProposalRefinementScheduleConfig::default(),
        }
    }

    /// Validates all legal and checked cross-field invariants.
    pub fn validate(&self) -> Result<ValidatedLnsSearchConfig, LnsSearchConfigError> {
        validation::validate(self.clone())
    }

    /// Returns deterministic canonical JSON bytes for this versioned POD.
    pub fn canonical_json(&self) -> Result<Vec<u8>, LnsSearchConfigError> {
        self.validate().map(|validated| validated.canonical_json())
    }

    pub(crate) fn legacy_options(&self) -> Result<LnsOptions, LnsSearchConfigError> {
        let LnsRunLimit::DeterministicIterations {
            seed,
            max_iterations,
        } = self.termination.limit
        else {
            return Err(LnsSearchConfigError::PreviewOnlyLimit);
        };
        Ok(LnsOptions {
            budget: SearchBudget::iterations(seed, max_iterations)
                .with_optional_checkpoint(self.checkpoint.completed_iterations),
            violation_limit: rules::evidence_violation_limit(self.evidence.max_final_violations)?,
            evidence_kind: self.evidence.kind,
            acceptance: self.trajectory.acceptance.clone(),
            target_score: self.termination.target_score.clone(),
            final_state_policy: self.trajectory.final_state_policy,
            memory: self.memory.clone(),
            archive: self.restart.archive.clone(),
            exploration: self.neighborhood.phase_exploration.clone(),
            pre_lns_operators: self.pre_lns_operators.clone(),
            proposal_refiners: self.proposal_refiners.clone(),
        })
    }
}

trait OptionalCheckpoint {
    fn with_optional_checkpoint(self, checkpoint: Option<u64>) -> Self;
}

impl OptionalCheckpoint for SearchBudget {
    fn with_optional_checkpoint(mut self, checkpoint: Option<u64>) -> Self {
        self.checkpoint_iterations = checkpoint;
        self
    }
}
