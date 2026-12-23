// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Time-free and single-report projections for candidate-selection reports.

use super::{
    CandidateSelectionPoolReport, CandidateSelectionPoolWorkMetrics,
    DeterministicCandidateSelectionPoolReport,
};

#[expect(
    clippy::multiple_inherent_impl,
    reason = "projection methods remain grouped separately from report accessors"
)]
impl CandidateSelectionPoolReport {
    /// Return the canonical projection that excludes wall-clock telemetry.
    #[must_use]
    pub fn deterministic_projection(&self) -> DeterministicCandidateSelectionPoolReport {
        DeterministicCandidateSelectionPoolReport {
            problem: self.problem.clone(),
            backend: self.backend,
            status: self.status.clone(),
            pool_status: self.pool_status,
            requested_count: self.requested_count,
            returned_count: self.returned_count,
            observed_solutions: self.observed_solutions,
            deduplicated_count: self.deduplicated_count,
            assignments_visited: self.assignments_visited,
            solutions: self.solutions.clone(),
            evidence: self.evidence.clone(),
            work_metrics: self.pool_metrics.as_ref().map(|metrics| {
                CandidateSelectionPoolWorkMetrics {
                    translation_count: metrics.translation_count,
                    exclusion_post_count: metrics.exclusion_post_count,
                    solve_count: metrics.solve_count,
                }
            }),
        }
    }
}
