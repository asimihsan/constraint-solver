// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Candidate-selection backend reports.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{BackendEvidence, BackendSlot, CandidateSelectionCommonEvidence, MultiLevelScore};

use super::{
    CandidateSelectionAssignment, CandidateSelectionNonEmptySolutions,
    CandidateSelectionSolutionRetention, CandidateSelectionStatus,
};

/// Result returned by a candidate-selection backend.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CandidateSelectionReport {
    /// Problem name.
    problem: String,
    /// Backend name.
    backend: BackendSlot,
    /// Solve status.
    status: CandidateSelectionStatus,
    /// Best solver-side assignment if one was found.
    assignment: Option<CandidateSelectionAssignment>,
    /// Solver-side selection score for the best assignment.
    ///
    /// This score sums selected candidate costs only. Domains should apply the
    /// assignment and recompute their own score before using the result as
    /// domain-authoritative evidence.
    score: Option<MultiLevelScore>,
    /// Deterministic assignment count when the backend can report it.
    assignments_visited: Option<u64>,
    /// Typed backend evidence.
    evidence: Vec<BackendEvidence>,
}

#[derive(Deserialize)]
struct CandidateSelectionReportWire {
    problem: String,
    backend: BackendSlot,
    status: CandidateSelectionStatus,
    assignment: Option<CandidateSelectionAssignment>,
    score: Option<MultiLevelScore>,
    assignments_visited: Option<u64>,
    evidence: Vec<BackendEvidence>,
}

impl<'de> Deserialize<'de> for CandidateSelectionReport {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = CandidateSelectionReportWire::deserialize(deserializer)?;
        self::outcome::from_single_wire(
            wire.problem,
            wire.backend,
            wire.status,
            wire.assignment,
            wire.score,
            wire.assignments_visited,
            wire.evidence,
        )
        .map(CandidateSelectionOutcome::into_report)
        .map_err(serde::de::Error::custom)
    }
}

impl CandidateSelectionReport {
    #[must_use]
    /// Returns the problem identity.
    pub fn problem(&self) -> &str {
        &self.problem
    }
    /// Returns the backend identity.
    #[must_use]
    pub const fn backend(&self) -> BackendSlot {
        self.backend
    }
    /// Returns the typed solve status.
    #[must_use]
    pub fn status(&self) -> CandidateSelectionStatus {
        self.status.clone()
    }
    /// Returns the best assignment, when one was found.
    #[must_use]
    pub const fn assignment(&self) -> Option<&CandidateSelectionAssignment> {
        self.assignment.as_ref()
    }
    /// Returns the best solver-side score, when one was found.
    #[must_use]
    pub const fn score(&self) -> Option<&MultiLevelScore> {
        self.score.as_ref()
    }
    /// Returns deterministic assignment work, when supported.
    #[must_use]
    pub const fn assignments_visited(&self) -> Option<u64> {
        self.assignments_visited
    }
    /// Returns serialized backend evidence.
    #[must_use]
    pub fn evidence(&self) -> &[BackendEvidence] {
        &self.evidence
    }
}

/// Whether a backend produced the requested candidate-selection solution pool.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CandidateSelectionPoolStatus {
    /// Backend proved the available distinct solution pool was exhausted.
    Exhausted,
    /// Backend retained solutions from a larger or budget-limited search.
    Truncated,
    /// Backend can only supply one solution for this request.
    SingleCandidate,
    /// Backend does not support solution-pool semantics.
    Unsupported,
}

/// One ranked candidate-selection solution in a deterministic pool.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CandidateSelectionSolution {
    /// Public assignment for this solution.
    pub assignment: CandidateSelectionAssignment,
    /// Solver-side candidate-selection score for this assignment.
    pub score: MultiLevelScore,
    /// Zero-based solver rank after score and stable-ID tie-breaking.
    pub rank: u64,
}

impl CandidateSelectionSolution {
    /// Returns the immutable assignment view.
    #[must_use]
    pub const fn assignment(&self) -> &CandidateSelectionAssignment {
        &self.assignment
    }

    /// Returns the immutable score view.
    #[must_use]
    pub const fn score(&self) -> &MultiLevelScore {
        &self.score
    }
}

/// Phase counters and wall-clock timings for one solution-pool request.
///
/// Backends that translate a model and enumerate ranked alternatives populate
/// this so callers can observe how much work each pool phase performed. A
/// backend that translates its model once and posts exclusions incrementally
/// reports `translation_count == 1` and one exclusion post per excluded
/// assignment.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CandidateSelectionPoolPhaseMetrics {
    /// Number of full model translations performed for the request.
    pub translation_count: u64,
    /// Number of exclusion constraints posted across all solves.
    pub exclusion_post_count: u64,
    /// Number of backend solve calls issued for the request.
    pub solve_count: u64,
    /// Total wall-clock time spent translating the model.
    pub translation_duration: Duration,
    /// Total wall-clock time spent posting exclusion constraints.
    pub exclusion_duration: Duration,
    /// Total wall-clock time spent inside backend solve calls.
    pub solve_duration: Duration,
    /// Total wall-clock time spent ranking returned solutions.
    pub ranking_duration: Duration,
}

/// Timing-free pool work counters included in deterministic evidence.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct CandidateSelectionPoolWorkMetrics {
    /// Number of full model translations.
    pub translation_count: u64,
    /// Number of posted exclusions.
    pub exclusion_post_count: u64,
    /// Number of backend solve calls, including an exhaustion proof solve.
    pub solve_count: u64,
}

/// Canonical timing-free projection for readable reproducibility checks.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DeterministicCandidateSelectionPoolReport {
    /// Problem name.
    pub problem: String,
    /// Backend identity.
    pub backend: BackendSlot,
    /// Terminal solve status.
    pub status: CandidateSelectionStatus,
    /// Terminal pool status.
    pub pool_status: CandidateSelectionPoolStatus,
    /// Requested solution count.
    pub requested_count: usize,
    /// Returned solution count.
    pub returned_count: usize,
    /// Number of distinct solutions observed before retaining the prefix.
    pub observed_solutions: usize,
    /// Removed duplicate count.
    pub deduplicated_count: usize,
    /// Deterministic assignment count when supported.
    pub assignments_visited: Option<u64>,
    /// Ranked deterministic solutions.
    pub solutions: Vec<CandidateSelectionSolution>,
    /// Typed non-time backend evidence.
    pub evidence: Vec<BackendEvidence>,
    /// Timing-free work counters.
    pub work_metrics: Option<CandidateSelectionPoolWorkMetrics>,
}

/// Deterministic solution-pool result from a candidate-selection backend.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CandidateSelectionPoolReport {
    /// Problem name.
    problem: String,
    /// Backend name.
    backend: BackendSlot,
    /// Backend status for the bounded solve.
    status: CandidateSelectionStatus,
    /// Whether the requested solution pool was exhausted or truncated.
    pool_status: CandidateSelectionPoolStatus,
    /// Number of solutions requested.
    requested_count: usize,
    /// Number of distinct solutions returned.
    returned_count: usize,
    /// Number of distinct solutions observed before retaining the requested prefix.
    observed_solutions: usize,
    /// Number of duplicate assignments removed by the backend.
    deduplicated_count: usize,
    /// Deterministic assignment count when the backend can report it.
    assignments_visited: Option<u64>,
    /// Ranked solutions in deterministic order.
    solutions: Vec<CandidateSelectionSolution>,
    /// Typed backend evidence.
    evidence: Vec<BackendEvidence>,
    /// Pool phase counters and timings when the backend records them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
}

#[derive(Deserialize)]
struct CandidateSelectionPoolReportWire {
    problem: String,
    backend: BackendSlot,
    status: CandidateSelectionStatus,
    pool_status: CandidateSelectionPoolStatus,
    requested_count: usize,
    returned_count: usize,
    observed_solutions: usize,
    deduplicated_count: usize,
    assignments_visited: Option<u64>,
    solutions: Vec<CandidateSelectionSolution>,
    evidence: Vec<BackendEvidence>,
    #[serde(default)]
    pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
}

impl<'de> Deserialize<'de> for CandidateSelectionPoolReport {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let wire = CandidateSelectionPoolReportWire::deserialize(deserializer)?;
        self::outcome::from_pool_wire(
            wire.problem,
            wire.backend,
            wire.status,
            wire.pool_status,
            wire.requested_count,
            wire.returned_count,
            wire.observed_solutions,
            wire.deduplicated_count,
            wire.assignments_visited,
            wire.solutions,
            wire.evidence,
            wire.pool_metrics,
        )
        .map(CandidateSelectionOutcome::into_pool_report)
        .map_err(serde::de::Error::custom)
    }
}

impl CandidateSelectionPoolReport {
    /// Projects the first ranked solution into the single-solution view.
    #[must_use]
    pub fn into_report(self) -> CandidateSelectionReport {
        let Self {
            problem,
            backend,
            status,
            solutions,
            assignments_visited,
            evidence,
            ..
        } = self;
        let first = solutions.into_iter().next();
        CandidateSelectionReport {
            problem,
            backend,
            status,
            assignment: first.as_ref().map(|solution| solution.assignment.clone()),
            score: first.map(|solution| solution.score),
            assignments_visited,
            evidence,
        }
    }

    #[must_use]
    /// Returns the problem identity.
    pub fn problem(&self) -> &str {
        &self.problem
    }
    /// Returns the backend identity.
    #[must_use]
    pub const fn backend(&self) -> BackendSlot {
        self.backend
    }
    /// Returns the typed solve status.
    #[must_use]
    pub fn status(&self) -> CandidateSelectionStatus {
        self.status.clone()
    }
    /// Returns the typed pool completion status.
    #[must_use]
    pub const fn pool_status(&self) -> CandidateSelectionPoolStatus {
        self.pool_status
    }
    /// Returns the requested pool size.
    #[must_use]
    pub const fn requested_count(&self) -> usize {
        self.requested_count
    }
    /// Returns the number of returned solutions.
    #[must_use]
    pub const fn returned_count(&self) -> usize {
        self.returned_count
    }
    /// Returns the number of distinct solutions observed before retaining the prefix.
    #[must_use]
    pub const fn observed_count(&self) -> usize {
        self.observed_solutions
    }
    /// Returns the number of deduplicated solutions.
    #[must_use]
    pub const fn deduplicated_count(&self) -> usize {
        self.deduplicated_count
    }
    /// Returns deterministic assignment work, when supported.
    #[must_use]
    pub const fn assignments_visited(&self) -> Option<u64> {
        self.assignments_visited
    }
    /// Returns ranked solutions.
    #[must_use]
    pub fn solutions(&self) -> &[CandidateSelectionSolution] {
        &self.solutions
    }
    /// Returns serialized backend evidence.
    #[must_use]
    pub fn evidence(&self) -> &[BackendEvidence] {
        &self.evidence
    }
    /// Returns optional pool phase metrics.
    #[must_use]
    pub const fn pool_metrics(&self) -> Option<&CandidateSelectionPoolPhaseMetrics> {
        self.pool_metrics.as_ref()
    }
}

/// Sealed typed solve result from which single and pool reports are derived.
///
/// ```compile_fail
/// use constraint_solver_model::CandidateSelectionOutcome;
/// let _forbidden = CandidateSelectionOutcome { problem: String::new() };
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateSelectionOutcome {
    problem: String,
    common: CandidateSelectionCommonEvidence,
    residual_evidence: crate::CandidateSelectionResidualEvidence,
    status: CandidateSelectionStatus,
    pool_status: CandidateSelectionPoolStatus,
    requested_count: usize,
    observed_solutions: usize,
    deduplicated_count: usize,
    assignments_visited: Option<u64>,
    solutions: Vec<CandidateSelectionSolution>,
    pool_metrics: Option<CandidateSelectionPoolPhaseMetrics>,
}

#[path = "reports_common_evidence.rs"]
mod common_evidence_parser;
#[path = "reports_outcome.rs"]
mod outcome;
#[path = "reports_projection.rs"]
mod projection;
#[path = "reports_validation.rs"]
mod validation;
pub use validation::OutcomeValidationError;

#[cfg(test)]
#[path = "reports_tests.rs"]
mod tests;
