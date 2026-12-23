// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Implementations for shared observability vocabulary.

use super::{CheckerStatus, ProofStatus, RunTier};

impl RunTier {
    /// Creates a custom run tier.
    #[must_use]
    pub fn custom(label: impl Into<String>) -> Self {
        Self::Custom {
            label: label.into(),
        }
    }

    /// Stable sink-facing label.
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Dev => "dev",
            Self::Ci => "ci",
            Self::Quick => "quick",
            Self::Large => "large",
            Self::Nightly => "nightly",
            Self::Custom { label } => label,
        }
    }
}

impl ProofStatus {
    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ProvenOptimal => "proven-optimal",
            Self::Feasible => "feasible",
            Self::ProvenInfeasible => "proven-infeasible",
            Self::Unknown => "unknown",
            Self::Unsupported => "unsupported",
        }
    }
}

impl CheckerStatus {
    /// Stable sink-facing label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::NotRun => "not-run",
            Self::Valid => "valid",
            Self::Invalid { .. } => "invalid",
        }
    }

    /// Converts an exact checker failure count into typed checker status.
    #[must_use]
    pub const fn from_failure_count(failure_count: usize) -> Self {
        if failure_count == 0 {
            Self::Valid
        } else {
            Self::Invalid { failure_count }
        }
    }
}
