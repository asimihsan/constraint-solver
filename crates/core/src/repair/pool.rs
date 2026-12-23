// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Repair-pool options and deterministic report evidence.

use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

pub use constraint_solver_model::RepairPoolStatus;

use crate::CandidateSelectionPoolPolicy;

use super::RepairEvidence;

/// Default number of repair candidates requested from batch-capable backends.
///
/// The default is intentionally larger than one so LNS can compare several
/// solver-side alternatives with the domain's authoritative post-apply score.
pub const DEFAULT_REPAIR_POOL_MAX_CANDIDATES: usize = 8;

/// Request for one repair backend to return a deterministic candidate pool.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairPoolOptions {
    /// Maximum number of distinct scoped assignments to return.
    pub max_candidates: NonZeroUsize,
    /// Equal-score retention policy used by candidate-selection backends.
    #[serde(default)]
    pub policy: CandidateSelectionPoolPolicy,
}

impl Default for RepairPoolOptions {
    fn default() -> Self {
        Self {
            max_candidates: default_repair_pool_max_candidates(),
            policy: CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        }
    }
}

impl RepairPoolOptions {
    /// Requests exactly one repair candidate.
    #[must_use]
    pub const fn one() -> Self {
        Self {
            max_candidates: NonZeroUsize::MIN,
            policy: CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        }
    }

    /// Requests up to `max_candidates` distinct repair candidates.
    #[must_use]
    pub const fn up_to(max_candidates: NonZeroUsize) -> Self {
        Self {
            max_candidates,
            policy: CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
        }
    }

    /// Returns the requested maximum as a plain count.
    #[must_use]
    pub const fn max_candidate_count(self) -> usize {
        self.max_candidates.get()
    }

    /// Returns the generic equal-score retention policy.
    #[must_use]
    pub const fn policy(self) -> CandidateSelectionPoolPolicy {
        self.policy
    }
}

/// Deterministic counts for one repair candidate pool.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RepairPoolReport {
    /// Whether the returned pool is complete, truncated, single-only, or unsupported.
    pub status: RepairPoolStatus,
    /// Number of candidates requested by the subproblem.
    pub requested_candidate_count: usize,
    /// Number of distinct candidates returned for domain evaluation.
    pub returned_candidate_count: usize,
    /// Number of duplicate assignments removed before domain evaluation.
    pub deduplicated_candidate_count: usize,
}

impl RepairPoolReport {
    /// Creates a pool report from deterministic backend counts.
    #[must_use]
    pub const fn new(
        status: RepairPoolStatus,
        requested_candidate_count: usize,
        returned_candidate_count: usize,
        deduplicated_candidate_count: usize,
    ) -> Self {
        Self {
            status,
            requested_candidate_count,
            returned_candidate_count,
            deduplicated_candidate_count,
        }
    }

    /// Report for a single-repair backend wrapped as a repair batch.
    #[must_use]
    pub const fn single_candidate(options: RepairPoolOptions) -> Self {
        Self::new(
            RepairPoolStatus::SingleCandidate,
            options.max_candidate_count(),
            1,
            0,
        )
    }

    /// Returns typed evidence for this repair pool.
    #[must_use]
    pub fn evidence(&self) -> Vec<RepairEvidence> {
        vec![
            RepairEvidence::RepairPoolStatus {
                status: self.status,
            },
            RepairEvidence::RepairPoolRequestedCandidateCount {
                count: crate::repair::evidence_count(self.requested_candidate_count),
            },
            RepairEvidence::RepairPoolReturnedCandidateCount {
                count: crate::repair::evidence_count(self.returned_candidate_count),
            },
            RepairEvidence::RepairPoolDeduplicatedCandidateCount {
                count: crate::repair::evidence_count(self.deduplicated_candidate_count),
            },
        ]
    }
}

const fn default_repair_pool_max_candidates() -> NonZeroUsize {
    match NonZeroUsize::new(DEFAULT_REPAIR_POOL_MAX_CANDIDATES) {
        Some(max_candidates) => max_candidates,
        None => NonZeroUsize::MIN,
    }
}
