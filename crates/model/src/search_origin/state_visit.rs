// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Solver-issued identities for the searchable state of a run.

use serde::{Deserialize, Serialize};

/// Caller-owned identity that resets solver-owned visit ordinals for one run.
pub type LnsDecisionRunId = String;

/// Solver-owned monotonic identity for a searchable state within one run.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SearchStateVisitId(pub u64);

impl SearchStateVisitId {
    /// The evidence-run entry state always has visit ordinal zero.
    pub const RUN_START: Self = Self(0);

    /// Reserves the next visit without mutating the counter.
    pub const fn checked_next(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }
}

/// Run-qualified searchable-state identity.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct SearchStateVisitIdentity {
    /// Caller-owned run identity.
    pub run_id: LnsDecisionRunId,
    /// Solver-owned ordinal within the run.
    pub ordinal: SearchStateVisitId,
}
