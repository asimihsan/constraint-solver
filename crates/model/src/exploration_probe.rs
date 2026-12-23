// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Passive exploration sequence identities and probe outcomes.

use serde::{Deserialize, Serialize};

/// Stable identity for an ordered exploration sequence arm.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct LnsExplorationSequenceKey {
    /// Stable step identities in order.
    pub steps: Vec<LnsExplorationSequenceStepKey>,
}

/// Stable identity for one step in an exploration sequence arm.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct LnsExplorationSequenceStepKey {
    /// Selected operator ID when available, otherwise the neighborhood name.
    pub identity: String,
    /// Zero-based repeat attempt for this identity at this exploration node.
    pub attempt_index: u32,
}

impl LnsExplorationSequenceStepKey {
    /// Creates a sequence-step key from an identity and repeat attempt index.
    #[must_use]
    pub fn new(identity: impl Into<String>, attempt_index: u32) -> Self {
        Self {
            identity: identity.into(),
            attempt_index,
        }
    }
}

/// Final outcome for one exploration probe.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LnsExplorationProbeOutcome {
    /// Probe sequence was accepted and selected for commit.
    Committed,
    /// Probe sequence was accepted but another accepted probe ranked higher.
    Accepted,
    /// Probe sequence stopped because a step was rejected.
    Rejected,
    /// Probe sequence stopped because a step could not build a repair model.
    BuildFailed,
    /// Probe sequence stopped because backend repair was infeasible.
    Infeasible,
    /// Probe sequence stopped because backend repair was unsupported.
    Unsupported,
    /// Probe sequence stopped because backend repair timed out.
    Timeout,
    /// Accepted prefix had no eligible continuation.
    NoContinuation,
}
