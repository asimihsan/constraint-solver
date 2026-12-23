// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Reward-update source for adaptive operator selection.

use serde::{Deserialize, Serialize};

use super::policy::OperatorSelectionPolicyKind;

/// Source allowed to update adaptive operator-selection rewards.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorRewardUpdateSource {
    /// Update adaptive weights from selected-neighborhood feedback.
    #[default]
    ImmediateFeedback,
    /// Update adaptive weights from external reward-ledger summaries.
    LedgerSummary,
    /// Forward feedback to child selectors, but do not update adaptive weights.
    Disabled,
}

impl OperatorRewardUpdateSource {
    /// Stable trace/log label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ImmediateFeedback => "immediate-feedback",
            Self::LedgerSummary => "ledger-summary",
            Self::Disabled => "disabled",
        }
    }
}

/// Result of feeding one reward-ledger summary into an operator selector.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OperatorRewardSummaryObservation {
    /// A reward delta updated at least one matching adaptive slot.
    Applied,
    /// Ledger segment evidence moved a matching adaptive slot without a reward
    /// delta.
    SegmentAdjusted,
    /// The selector is configured to learn from a different reward source.
    IgnoredSource {
        /// Currently configured reward-update source.
        configured: OperatorRewardUpdateSource,
    },
    /// The effective selection policy does not consume adaptive reward weights.
    IgnoredPolicy {
        /// Effective policy after debug overrides.
        policy: OperatorSelectionPolicyKind,
    },
    /// No registered operator action matched the summary credit key.
    NoMatchingCredit,
    /// The summary matched a slot but carried no new cumulative reward data.
    DuplicateOrNoDelta,
    /// The summary moved backwards relative to the stored cumulative watermark.
    StaleOrRegressed,
}

impl OperatorRewardSummaryObservation {
    /// Returns true when the summary changed selector reward state.
    #[must_use]
    pub const fn changed_state(self) -> bool {
        match self {
            Self::Applied | Self::SegmentAdjusted => true,
            Self::IgnoredSource { .. }
            | Self::IgnoredPolicy { .. }
            | Self::NoMatchingCredit
            | Self::DuplicateOrNoDelta
            | Self::StaleOrRegressed => false,
        }
    }
}
