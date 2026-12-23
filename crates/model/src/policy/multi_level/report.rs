// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Versioned multi-level acceptance evidence.

use serde::{Deserialize, Serialize};

use crate::{
    AcceptanceOutcome, AcceptancePolicyName, AcceptancePolicyParameters, AcceptanceReason,
    EvaluatedScore,
};

use super::MultiLevelAcceptanceFailure;

/// Serialization version for multi-level acceptance reports.
pub const MULTI_LEVEL_ACCEPTANCE_REPORT_SCHEMA_VERSION: u32 = 1;

/// Multi-level acceptance report.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MultiLevelAcceptanceReport {
    /// Version of this serialized acceptance-report schema.
    pub schema_version: u32,
    /// Stable policy name.
    pub policy: AcceptancePolicyName,
    /// Effective policy parameters.
    pub parameters: AcceptancePolicyParameters,
    /// Current evaluated score.
    pub current: EvaluatedScore,
    /// Candidate evaluated score.
    pub candidate: EvaluatedScore,
    /// Best evaluated score before the decision.
    pub best: EvaluatedScore,
    /// Acceptance outcome.
    pub outcome: AcceptanceOutcome,
    /// Deterministic decision reason.
    pub reason: AcceptanceReason,
    /// Per-level non-negative candidate deterioration against current, when evaluated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deterioration: Option<Vec<i64>>,
    /// Typed validation/arithmetic failure, when comparison was rejected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<MultiLevelAcceptanceFailure>,
}

impl MultiLevelAcceptanceReport {
    /// Returns whether the proposal should become current.
    pub const fn accepted(&self) -> bool {
        self.outcome.accepted()
    }
}
