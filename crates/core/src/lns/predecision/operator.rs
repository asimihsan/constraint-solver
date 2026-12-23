// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Operator-domain member values.

use crate::LnsOperatorAction;
use serde::{Deserialize, Serialize};

/// Eligibility known before invoking an operator's child selector.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PredecisionOperatorEligibility {
    /// The configured action may be selected.
    Eligible,
    /// The action is unavailable from pre-choice facts alone.
    Ineligible {
        /// Typed pre-child reason.
        reason: PredecisionOperatorIneligibilityReason,
    },
}

impl PredecisionOperatorEligibility {
    /// Returns whether this action is eligible before child invocation.
    #[must_use]
    pub const fn is_eligible(&self) -> bool {
        matches!(self, Self::Eligible)
    }
}

/// Why an operator is ineligible before its child selector runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PredecisionOperatorIneligibilityReason {
    /// A declared precondition is false in the current pre-state.
    PreconditionsUnsatisfied,
    /// The configured capability is unavailable in this backend.
    CapabilityUnavailable,
    /// The action was disabled by pre-choice policy.
    Disabled,
}

/// One action and its pre-choice eligibility at a canonical ordinal.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PredecisionOperatorEntry {
    /// Gap-free canonical ordinal.
    pub canonical_ordinal: u64,
    /// Complete configured operator action.
    pub action: LnsOperatorAction,
    /// Eligibility known without invoking the action's child.
    pub eligibility: PredecisionOperatorEligibility,
}

impl PredecisionOperatorEntry {
    /// Creates an eligible row.
    #[must_use]
    pub const fn eligible(canonical_ordinal: u64, action: LnsOperatorAction) -> Self {
        Self {
            canonical_ordinal,
            action,
            eligibility: PredecisionOperatorEligibility::Eligible,
        }
    }

    /// Creates a pre-choice ineligible row.
    #[must_use]
    pub const fn ineligible(
        canonical_ordinal: u64,
        action: LnsOperatorAction,
        reason: PredecisionOperatorIneligibilityReason,
    ) -> Self {
        Self {
            canonical_ordinal,
            action,
            eligibility: PredecisionOperatorEligibility::Ineligible { reason },
        }
    }
}
