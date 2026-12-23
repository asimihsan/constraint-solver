// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared observability vocabulary.

use serde::{Deserialize, Serialize};

use super::event::ObservabilityPhase;
use crate::{EvaluatedScore, ModelSourceId, RepairCandidateId};

/// Solver release identifier stored in every structured run record.
pub const SOLVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Typed reason a field is unavailable in an observability record.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservabilityMissingReason {
    /// The backend contract does not report this value yet.
    BackendDidNotReport,
    /// The current run did not measure this value.
    NotMeasured,
    /// The value does not apply to this target or event.
    NotApplicable,
    /// The source report does not retain this field yet.
    NotCapturedInReport,
    /// The value belongs to a planned profiling hook.
    FutureProfilingHook,
    /// Relationship graph evidence was not supplied for this run.
    RelationshipGraphUnavailable,
    /// Feasible-solution timeline events are not reported by this backend yet.
    SolutionTimelineUnavailable,
    /// A checker was not executed for this record.
    CheckerNotRun,
}

/// A value that is either reported or absent for a typed reason.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservedValue<T> {
    /// The value was reported.
    Reported(T),
    /// The value is intentionally unavailable.
    Unavailable {
        /// Machine-readable missingness reason.
        reason: ObservabilityMissingReason,
    },
}

impl<T> ObservedValue<T> {
    /// Wraps a reported value.
    #[must_use]
    pub const fn reported(value: T) -> Self {
        Self::Reported(value)
    }

    /// Records a typed missingness reason.
    #[must_use]
    pub const fn unavailable(reason: ObservabilityMissingReason) -> Self {
        Self::Unavailable { reason }
    }
}
/// Run tier used by dev, CI, and benchmark manifests.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RunTier {
    /// Fast developer feedback.
    Dev,
    /// Continuous-integration gates.
    Ci,
    /// Explicit quick benchmark tier.
    Quick,
    /// Larger report-only benchmark tier.
    Large,
    /// Scheduled nightly benchmark tier.
    Nightly,
    /// Domain or harness-specific tier.
    Custom {
        /// Stable tier label.
        label: String,
    },
}

/// Proof category derived from backend solve or search status.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProofStatus {
    /// Optimality was proven.
    ProvenOptimal,
    /// Feasibility was shown without an optimality proof.
    Feasible,
    /// Infeasibility was proven.
    ProvenInfeasible,
    /// The backend stopped with unknown proof status.
    Unknown,
    /// The request was unsupported.
    Unsupported,
}

/// Source-independent checker status used by observability constructors.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckerStatus {
    /// No checker ran for this record.
    NotRun,
    /// The checker validated the assignment or solution.
    Valid,
    /// The checker rejected the assignment or solution.
    Invalid {
        /// Number of checker failures.
        failure_count: usize,
    },
}

/// Categorical lexicographic objective change.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveOutcome {
    /// The later score is lexicographically better.
    Improved,
    /// Both score vectors are equal.
    Unchanged,
    /// The later score is lexicographically worse.
    Worsened,
    /// The scores use different schemas and cannot be compared.
    Incomparable,
}

pub(in crate::observability) fn objective_outcome(
    before: &EvaluatedScore,
    after: &EvaluatedScore,
) -> ObjectiveOutcome {
    match after.compare_score(before) {
        Ok(std::cmp::Ordering::Less) => ObjectiveOutcome::Improved,
        Ok(std::cmp::Ordering::Equal) => ObjectiveOutcome::Unchanged,
        Ok(std::cmp::Ordering::Greater) => ObjectiveOutcome::Worsened,
        Err(_) => ObjectiveOutcome::Incomparable,
    }
}

pub(in crate::observability) const fn rate_per_second(
    units: u64,
    runtime: &RuntimeMetrics,
) -> ObservedValue<Ratio> {
    let ObservedValue::Reported(wall_time_ms) = runtime.wall_time_ms else {
        return ObservedValue::unavailable(ObservabilityMissingReason::NotMeasured);
    };
    if wall_time_ms == 0 {
        return ObservedValue::unavailable(ObservabilityMissingReason::NotMeasured);
    }
    ObservedValue::reported(Ratio::new(units.saturating_mul(1_000), wall_time_ms))
}

/// Stable identity and manifest metadata for one solver run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RunMetadata {
    /// Solver crate version.
    pub solver_version: String,
    /// Stable model family, e.g. `finite-domain-cp` or a benchmark family.
    pub model_family: ModelSourceId,
    /// Stable instance ID within the model family.
    pub instance_id: ModelSourceId,
    /// Readable model or fixture identifier supplied by the harness.
    pub model_id: ModelSourceId,
    /// Deterministic seed.
    pub seed: u64,
    /// Run tier.
    pub run_tier: RunTier,
    /// Optional manifest row ID for benchmark artifacts.
    pub manifest_row: Option<ModelSourceId>,
    /// Optional command that produced the record.
    pub command: Option<String>,
}

impl RunMetadata {
    /// Creates run metadata with the current crate version.
    #[must_use]
    pub fn new(
        model_family: impl Into<ModelSourceId>,
        instance_id: impl Into<ModelSourceId>,
        model_id: impl Into<ModelSourceId>,
        seed: u64,
        run_tier: RunTier,
    ) -> Self {
        Self {
            solver_version: SOLVER_VERSION.to_owned(),
            model_family: model_family.into(),
            instance_id: instance_id.into(),
            model_id: model_id.into(),
            seed,
            run_tier,
            manifest_row: None,
            command: None,
        }
    }

    /// Attaches a benchmark manifest row ID.
    #[must_use]
    pub fn with_manifest_row(mut self, manifest_row: impl Into<ModelSourceId>) -> Self {
        self.manifest_row = Some(manifest_row.into());
        self
    }

    /// Attaches the command that produced the record.
    #[must_use]
    pub fn with_command(mut self, command: impl Into<String>) -> Self {
        self.command = Some(command.into());
        self
    }
}

/// Stable trace/span fields derived from a structured observability row.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ObservabilitySpan {
    /// Span phase.
    pub phase: ObservabilityPhase,
    /// Backend name when one is involved.
    pub backend: Option<String>,
    /// Readable model identifier attached to the run.
    pub model_id: ModelSourceId,
    /// Deterministic seed.
    pub seed: u64,
    /// Run tier.
    pub run_tier: RunTier,
    /// Benchmark manifest row ID when available.
    pub manifest_row: Option<ModelSourceId>,
    /// LNS iteration when the record is iteration-scoped.
    pub iteration: Option<u64>,
    /// Candidate ID when the record is candidate-scoped.
    pub candidate_id: Option<RepairCandidateId>,
}

impl ObservabilitySpan {
    /// Creates span fields from run metadata.
    #[must_use]
    pub fn new(phase: ObservabilityPhase, run: &RunMetadata) -> Self {
        Self {
            phase,
            backend: None,
            model_id: run.model_id.clone(),
            seed: run.seed,
            run_tier: run.run_tier.clone(),
            manifest_row: run.manifest_row.clone(),
            iteration: None,
            candidate_id: None,
        }
    }

    /// Attaches a backend name.
    #[must_use]
    pub fn with_backend(mut self, backend: impl Into<String>) -> Self {
        self.backend = Some(backend.into());
        self
    }

    /// Attaches an LNS iteration number.
    #[must_use]
    pub const fn with_iteration(mut self, iteration: u64) -> Self {
        self.iteration = Some(iteration);
        self
    }

    /// Attaches a repair candidate ID.
    #[must_use]
    pub fn with_candidate_id(mut self, candidate_id: RepairCandidateId) -> Self {
        self.candidate_id = Some(candidate_id);
        self
    }
}

/// Runtime metrics captured outside backend reports.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RuntimeMetrics {
    /// Wall-clock runtime in milliseconds.
    pub wall_time_ms: ObservedValue<u64>,
    /// Backend deterministic effort if exposed.
    pub deterministic_effort: ObservedValue<u64>,
    /// Search nodes if exposed.
    pub nodes: ObservedValue<u64>,
    /// Search failures if exposed.
    pub fails: ObservedValue<u64>,
    /// Propagation count if exposed.
    pub propagations: ObservedValue<u64>,
    /// Restart count if exposed.
    pub restarts: ObservedValue<u64>,
    /// Peak memory in bytes if measured.
    pub peak_memory_bytes: ObservedValue<u64>,
    /// Time to first feasible solution in milliseconds.
    pub time_to_first_feasible_ms: ObservedValue<u64>,
    /// Time to best feasible solution in milliseconds.
    pub time_to_best_ms: ObservedValue<u64>,
}

impl RuntimeMetrics {
    /// Creates metrics where every field is explicitly unavailable.
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            wall_time_ms: ObservedValue::unavailable(ObservabilityMissingReason::NotMeasured),
            deterministic_effort: ObservedValue::unavailable(
                ObservabilityMissingReason::BackendDidNotReport,
            ),
            nodes: ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport),
            fails: ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport),
            propagations: ObservedValue::unavailable(
                ObservabilityMissingReason::BackendDidNotReport,
            ),
            restarts: ObservedValue::unavailable(ObservabilityMissingReason::BackendDidNotReport),
            peak_memory_bytes: ObservedValue::unavailable(ObservabilityMissingReason::NotMeasured),
            time_to_first_feasible_ms: ObservedValue::unavailable(
                ObservabilityMissingReason::SolutionTimelineUnavailable,
            ),
            time_to_best_ms: ObservedValue::unavailable(
                ObservabilityMissingReason::SolutionTimelineUnavailable,
            ),
        }
    }

    /// Records measured wall-clock time.
    #[must_use]
    pub const fn with_wall_time_ms(mut self, wall_time_ms: u64) -> Self {
        self.wall_time_ms = ObservedValue::reported(wall_time_ms);
        self
    }

    /// Records measured peak memory.
    #[must_use]
    pub const fn with_peak_memory_bytes(mut self, peak_memory_bytes: u64) -> Self {
        self.peak_memory_bytes = ObservedValue::reported(peak_memory_bytes);
        self
    }

    /// Records measured time to first feasible solution.
    #[must_use]
    pub const fn with_time_to_first_feasible_ms(mut self, time_to_first_feasible_ms: u64) -> Self {
        self.time_to_first_feasible_ms = ObservedValue::reported(time_to_first_feasible_ms);
        self
    }

    /// Records measured time to best feasible solution.
    #[must_use]
    pub const fn with_time_to_best_ms(mut self, time_to_best_ms: u64) -> Self {
        self.time_to_best_ms = ObservedValue::reported(time_to_best_ms);
        self
    }
}

/// Profiling artifact family.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProfileArtifactKind {
    /// CPU profile artifact.
    Cpu,
    /// Memory profile artifact.
    Memory,
}

/// Tool-specific scalar summary extracted from a profile artifact.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct ProfileToolSummaryField {
    /// Stable summary key.
    pub key: String,
    /// Stable summary value.
    pub value: String,
}

impl ProfileToolSummaryField {
    /// Creates one profile summary field.
    #[must_use]
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
        }
    }
}

/// Metadata linking an observability run row to a CPU or memory profile.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProfileArtifactMetadata {
    /// Profile artifact family.
    pub kind: ProfileArtifactKind,
    /// Command that produced the profile.
    pub command: String,
    /// Benchmark manifest row ID.
    pub manifest_row: Option<ModelSourceId>,
    /// Run tier.
    pub run_tier: RunTier,
    /// Backend name.
    pub backend: String,
    /// Deterministic seed.
    pub seed: u64,
    /// Readable model identifier.
    pub model_id: ModelSourceId,
    /// Checker status at profile time.
    pub checker_status: CheckerStatus,
    /// Output path for the profile artifact.
    pub output_path: String,
    /// Optional tool-specific profile summary fields.
    pub tool_summary_fields: Vec<ProfileToolSummaryField>,
}

impl ProfileArtifactMetadata {
    /// Creates profile metadata tied to a run.
    #[must_use]
    pub fn new(
        kind: ProfileArtifactKind,
        command: impl Into<String>,
        backend: impl Into<String>,
        run: &RunMetadata,
        checker_status: CheckerStatus,
        output_path: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            command: command.into(),
            manifest_row: run.manifest_row.clone(),
            run_tier: run.run_tier.clone(),
            backend: backend.into(),
            seed: run.seed,
            model_id: run.model_id.clone(),
            checker_status,
            output_path: output_path.into(),
            tool_summary_fields: Vec::new(),
        }
    }

    /// Adds one profile summary field.
    #[must_use]
    pub fn with_summary_field(mut self, field: ProfileToolSummaryField) -> Self {
        self.tool_summary_fields.push(field);
        self.tool_summary_fields.sort();
        self.tool_summary_fields.dedup();
        self
    }
}

/// Exact rational aggregate for rates in deterministic reports.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct Ratio {
    /// Numerator.
    pub numerator: u64,
    /// Denominator.
    pub denominator: u64,
}

impl Ratio {
    /// Creates a deterministic ratio without floating-point drift.
    #[must_use]
    pub const fn new(numerator: u64, denominator: u64) -> Self {
        Self {
            numerator,
            denominator,
        }
    }
}
