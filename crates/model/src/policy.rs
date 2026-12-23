// Copyright 2025 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Schema-bound acceptance policy boundaries.

mod multi_level;

pub use multi_level::{
    AcceptanceObservationError, AcceptanceScoreRole, MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION,
    MultiLevelAcceptanceFailure, MultiLevelAcceptancePolicyConfig, MultiLevelAcceptancePolicyState,
    MultiLevelAcceptanceReport, MultiLevelAcceptanceReportField,
    MultiLevelAcceptanceReportValidationError, MultiLevelAcceptanceThresholds,
    ThresholdConfigError,
};

use serde::{Deserialize, Serialize};

/// Stable acceptance policy identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AcceptancePolicyName {
    /// Greedy acceptance.
    Greedy,
    /// Not-worse acceptance.
    NotWorse,
    /// Late acceptance.
    Late,
}

/// Effective parameters for an acceptance decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AcceptancePolicyParameters {
    /// Greedy acceptance has no stateful parameters.
    Greedy,
    /// Not-worse acceptance has no stateful parameters.
    NotWorse,
    /// Late-acceptance state observed for the decision.
    Late {
        /// Effective history length.
        history_len: usize,
        /// Ring-buffer threshold slot consulted for the decision.
        threshold_index: usize,
    },
}

/// Deterministic reason for an acceptance decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AcceptanceReason {
    /// Candidate strictly improved the current score.
    ImprovesCurrent,
    /// Candidate was not strictly better than the current score.
    NotStrictlyBetterThanCurrent,
    /// Candidate exactly equaled the current score.
    EqualsCurrent,
    /// Candidate was strictly worse than the current score.
    StrictlyWorseThanCurrent,
    /// Candidate was no worse than the late-acceptance threshold.
    NoWorseThanLateThreshold,
    /// Candidate exceeded current and late thresholds.
    NotStrictlyBetterThanCurrentAndWorseThanLateThreshold,
    /// Candidate deterioration stayed within every configured level limit.
    WithinPerLevelThresholds,
    /// Validation or arithmetic rejected the evidence.
    InvalidScoreEvidence,
}

/// Outcome category for one acceptance decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AcceptanceOutcome {
    /// Candidate improved current and was accepted.
    AcceptedImprovement,
    /// Candidate satisfied policy without improving current.
    AcceptedNonImprovement,
    /// Candidate was rejected.
    Rejected,
}

impl AcceptanceOutcome {
    /// Returns whether the proposal should become current.
    #[must_use]
    pub const fn accepted(self) -> bool {
        matches!(
            self,
            Self::AcceptedImprovement | Self::AcceptedNonImprovement
        )
    }
}
