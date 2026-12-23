// Copyright 2026 Asim Ihsan
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// SPDX-License-Identifier: MPL-2.0

//! Serialized caller-defined role schedules and closed outcome policy.

use serde::{Deserialize, Serialize};

use crate::LnsOperatorId;

/// Closed reset scope for pre-LNS draft-attempt allowances.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PreLnsDraftAttemptResetScope {
    /// Reset for every exact named operator visit.
    PerVisit,
}

/// Closed reset scope for refinement draft-attempt allowances.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProposalRefinementDraftAttemptResetScope {
    /// Reset for every exact refiner input occurrence.
    PerInput,
}

/// Exact semantics attached to one resolved deterministic work maximum.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkLimitSemantics {
    /// Maxima include the named boundary value.
    pub inclusive: bool,
    /// Disabled entries consume zero work and are never invoked.
    pub disabled_consumes_zero: bool,
}

impl Default for WorkLimitSemantics {
    fn default() -> Self {
        Self {
            inclusive: true,
            disabled_consumes_zero: true,
        }
    }
}

/// Legal response to one declared pre-LNS operator outcome.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PreLnsOutcomeAction {
    /// Preserve state and continue to the next configured visit.
    ContinueSchedule,
    /// End the run without publishing partial operator output.
    TerminateRun,
}

/// Closed pre-LNS policy for non-success outcomes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsOutcomePolicy {
    /// Operator does not support this occurrence.
    pub unsupported: PreLnsOutcomeAction,
    /// Draft-attempt allowance was exhausted.
    pub work_exhausted: PreLnsOutcomeAction,
    /// Operator reported an execution failure.
    pub failed: PreLnsOutcomeAction,
}

impl Default for PreLnsOutcomePolicy {
    fn default() -> Self {
        Self {
            unsupported: PreLnsOutcomeAction::ContinueSchedule,
            work_exhausted: PreLnsOutcomeAction::ContinueSchedule,
            failed: PreLnsOutcomeAction::TerminateRun,
        }
    }
}

/// One stable ordered pre-LNS schedule entry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsOperatorScheduleEntry {
    /// Stable runtime registry join key.
    pub operator_id: LnsOperatorId,
    /// Whether this entry may be invoked.
    pub enabled: bool,
    /// Inclusive retained-draft maximum for each named visit.
    pub max_drafts_per_visit: u64,
    /// Inclusive reserved draft-attempt maximum for each invocation.
    pub max_draft_attempts_per_invocation: u64,
    /// Closed invocation-local meter reset scope.
    pub draft_attempt_reset_scope: PreLnsDraftAttemptResetScope,
    /// Closed non-success policy.
    pub outcomes: PreLnsOutcomePolicy,
}

impl PreLnsOperatorScheduleEntry {
    /// Creates one enabled entry with explicit retained and attempted maxima.
    #[must_use]
    pub fn enabled(
        operator_id: LnsOperatorId,
        max_drafts_per_visit: u64,
        max_draft_attempts_per_invocation: u64,
    ) -> Self {
        Self {
            operator_id,
            enabled: true,
            max_drafts_per_visit,
            max_draft_attempts_per_invocation,
            draft_attempt_reset_scope: PreLnsDraftAttemptResetScope::PerVisit,
            outcomes: PreLnsOutcomePolicy::default(),
        }
    }
}

/// Ordered pre-LNS schedule; empty is the canonical disabled default.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PreLnsOperatorScheduleConfig {
    /// Canonical invocation order, including disabled entries.
    pub entries: Vec<PreLnsOperatorScheduleEntry>,
    /// Concrete serialized ceiling for all retained pre-LNS snapshots.
    pub max_retained_snapshot_bytes: u64,
}

impl PreLnsOperatorScheduleConfig {
    /// Creates the canonical empty disabled schedule.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            entries: Vec::new(),
            max_retained_snapshot_bytes: 0,
        }
    }

    /// Returns whether at least one caller-defined role is enabled.
    #[must_use]
    pub fn has_enabled_entries(&self) -> bool {
        self.entries.iter().any(|entry| entry.enabled)
    }
}

/// Legal response to one declared proposal-refinement outcome.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProposalRefinementOutcomeAction {
    /// Drop only the affected input branch.
    DropInput,
    /// Pass the affected input to the next layer unchanged.
    PassThroughInput,
    /// Discard the entire buffered layer and pass every layer input unchanged.
    RollbackLayerAndPassThrough,
    /// Discard the entire buffered layer and end the run.
    TerminateRun,
}

/// Closed refinement policy for non-success outcomes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProposalRefinementOutcomePolicy {
    /// Refiner does not support this input.
    pub unsupported: ProposalRefinementOutcomeAction,
    /// Draft-attempt allowance was exhausted.
    pub work_exhausted: ProposalRefinementOutcomeAction,
    /// Refiner reported an execution failure.
    pub failed: ProposalRefinementOutcomeAction,
}

impl Default for ProposalRefinementOutcomePolicy {
    fn default() -> Self {
        Self {
            unsupported: ProposalRefinementOutcomeAction::PassThroughInput,
            work_exhausted: ProposalRefinementOutcomeAction::PassThroughInput,
            failed: ProposalRefinementOutcomeAction::RollbackLayerAndPassThrough,
        }
    }
}

/// One stable ordered proposal-refinement schedule entry.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProposalRefinementScheduleEntry {
    /// Stable runtime registry join key.
    pub operator_id: LnsOperatorId,
    /// Whether this entry may be invoked.
    pub enabled: bool,
    /// Inclusive retained-output maximum reset for each exact input.
    pub max_outputs_per_input: u64,
    /// Inclusive reserved draft-attempt maximum for each invocation.
    pub max_draft_attempts_per_invocation: u64,
    /// Closed invocation-local meter reset scope.
    pub draft_attempt_reset_scope: ProposalRefinementDraftAttemptResetScope,
    /// Closed non-success policy.
    pub outcomes: ProposalRefinementOutcomePolicy,
}

impl ProposalRefinementScheduleEntry {
    /// Creates one enabled entry with explicit retained and attempted maxima.
    #[must_use]
    pub fn enabled(
        operator_id: LnsOperatorId,
        max_outputs_per_input: u64,
        max_draft_attempts_per_invocation: u64,
    ) -> Self {
        Self {
            operator_id,
            enabled: true,
            max_outputs_per_input,
            max_draft_attempts_per_invocation,
            draft_attempt_reset_scope: ProposalRefinementDraftAttemptResetScope::PerInput,
            outcomes: ProposalRefinementOutcomePolicy::default(),
        }
    }
}

/// Ordered refinement schedule; empty is the canonical disabled default.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProposalRefinementScheduleConfig {
    /// Canonical layer order, including disabled entries.
    pub entries: Vec<ProposalRefinementScheduleEntry>,
}

impl ProposalRefinementScheduleConfig {
    /// Creates the canonical empty disabled schedule.
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Returns whether at least one caller-defined role is enabled.
    #[must_use]
    pub fn has_enabled_entries(&self) -> bool {
        self.entries.iter().any(|entry| entry.enabled)
    }

    pub(in crate::lns) fn validate(&self) -> Result<(), super::LnsSearchConfigError> {
        super::validation::validate_refinement_schedule(self)
    }
}
