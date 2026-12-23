// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Portable operands shared by repair producers and report readers.

use serde::{Deserialize, Serialize};

use crate::{BackendSlot, CandidateSelectionPoolStatus, CapabilityIssue};

/// Intent for one bounded repair attempt.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum RepairMode {
    /// Find any feasible assignment for the selected neighborhood.
    #[default]
    Feasibility,
    /// Find an assignment that improves the current bounded subproblem.
    BoundedImprovement,
    /// Optimize a tiny selected neighborhood to local optimality.
    LocalOptimalityProof,
}

/// Repair model family attached to a bounded repair subproblem.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum RepairModelKind {
    /// Exact-one candidate-selection repair model.
    CandidateSelection,
}

impl RepairModelKind {
    /// Stable diagnostic label for this repair model family.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::CandidateSelection => "candidate-selection",
        }
    }
}

/// Whether a backend produced the requested repair-pool diversity.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RepairPoolStatus {
    /// Backend proved the available distinct candidate pool was exhausted.
    Exhausted,
    /// Backend returned a deterministic prefix of a larger or budget-limited pool.
    Truncated,
    /// Backend can only supply one candidate for this repair request.
    SingleCandidate,
    /// Backend cannot support pool semantics beyond its ordinary solve result.
    Unsupported,
}

impl RepairPoolStatus {
    /// Stable diagnostic label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Exhausted => "exhausted",
            Self::Truncated => "truncated",
            Self::SingleCandidate => "single-candidate",
            Self::Unsupported => "unsupported",
        }
    }
}

impl From<CandidateSelectionPoolStatus> for RepairPoolStatus {
    fn from(status: CandidateSelectionPoolStatus) -> Self {
        match status {
            CandidateSelectionPoolStatus::Exhausted => Self::Exhausted,
            CandidateSelectionPoolStatus::Truncated => Self::Truncated,
            CandidateSelectionPoolStatus::SingleCandidate => Self::SingleCandidate,
            CandidateSelectionPoolStatus::Unsupported => Self::Unsupported,
        }
    }
}

/// Why a caller selected one repair backend for a concrete subproblem.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RepairBackendDispatchReason {
    /// The caller explicitly selected the backend.
    Forced,
    /// The preferred backend's typed preflight supported the request.
    PreferredSupported {
        /// Preferred backend whose preflight succeeded.
        preferred_backend: BackendSlot,
    },
    /// The preferred backend was rejected before search, so another backend
    /// was selected without retrying a consumed solve.
    PreferredUnsupported {
        /// Preferred backend whose preflight failed.
        preferred_backend: BackendSlot,
        /// Typed capability issues that caused the fallback.
        issues: Vec<CapabilityIssue>,
    },
}
