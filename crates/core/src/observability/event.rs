// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Stable observability event and span names.

use serde::{Deserialize, Serialize};

/// Stable observability event names.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservabilityEventName {
    /// One model-first solve finished or stopped.
    SolveSummary,
    /// One generic local-search event.
    Search,
    /// One model lowering phase.
    SolveLowering,
    /// One backend solve or repair phase.
    Backend,
    /// One LNS run finished or stopped.
    LnsRunSummary,
    /// One LNS iteration completed.
    LnsIteration,
    /// One repair assembly phase.
    RepairAssembly,
    /// One LNS repair candidate was evaluated.
    LnsCandidate,
    /// One LNS complete-state archive event occurred.
    LnsArchive,
    /// One replayable LNS controller observation was projected.
    LnsControllerObservation,
    /// One search-memory phase.
    Memory,
    /// One acceptance policy phase.
    Acceptance,
    /// One checker phase.
    Checker,
    /// One benchmark harness phase.
    Benchmark,
}

impl ObservabilityEventName {
    /// Returns the stable dotted event name for tracing/logging projections.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SolveSummary => "solve.summary",
            Self::Search => "search",
            Self::SolveLowering => "solve.lowering",
            Self::Backend => "backend",
            Self::LnsRunSummary => "lns.run.summary",
            Self::LnsIteration => "lns.iteration",
            Self::RepairAssembly => "repair.assembly",
            Self::LnsCandidate => "lns.candidate",
            Self::LnsArchive => "lns.archive",
            Self::LnsControllerObservation => "lns.controller.observation",
            Self::Memory => "memory",
            Self::Acceptance => "acceptance",
            Self::Checker => "checker",
            Self::Benchmark => "benchmark",
        }
    }
}

/// Stable span phase names shared by JSONL rows and trace projections.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservabilityPhase {
    /// Whole solve workflow.
    Solve,
    /// Generic local-search event.
    Search,
    /// Model lowering.
    Lowering,
    /// Backend solve or repair execution.
    Backend,
    /// LNS iteration.
    LnsIteration,
    /// Repair assembly.
    RepairAssembly,
    /// Candidate evaluation.
    CandidateEvaluation,
    /// Complete-state archive selection, insertion, eviction, or restore.
    LnsArchive,
    /// Search memory checks and updates.
    Memory,
    /// Acceptance policy decision.
    Acceptance,
    /// Assignment or solution checker.
    Checker,
    /// Benchmark harness phase.
    Benchmark,
}

impl ObservabilityPhase {
    /// Returns the stable dotted span label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Solve => "solve",
            Self::Search => "search",
            Self::Lowering => "lowering",
            Self::Backend => "backend",
            Self::LnsIteration => "lns.iteration",
            Self::RepairAssembly => "repair.assembly",
            Self::CandidateEvaluation => "candidate.evaluation",
            Self::LnsArchive => "lns.archive",
            Self::Memory => "memory",
            Self::Acceptance => "acceptance",
            Self::Checker => "checker",
            Self::Benchmark => "benchmark",
        }
    }
}
