// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Observation-coherence evidence for stateful acceptance.

use serde::{Deserialize, Serialize};

use super::MultiLevelAcceptanceFailure;

/// Invariant preventing fabricated or stale reports from mutating policy history.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcceptanceObservationError {
    /// Report policy differs from state policy.
    PolicyMismatch,
    /// Stateful parameters do not identify the active history slot.
    ParametersMismatch,
    /// A report carrying failure evidence cannot be observed as accepted.
    ContainsFailure,
    /// Report current score differs from the authoritative state current score.
    StaleCurrent,
}

pub(super) const fn invalid_observation(
    reason: AcceptanceObservationError,
) -> MultiLevelAcceptanceFailure {
    MultiLevelAcceptanceFailure::InvalidObservation { reason }
}
