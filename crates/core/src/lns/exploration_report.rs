// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Public LNS exploration phase report types.

use serde::{Deserialize, Serialize};

use crate::{EvaluatedScore, MultiLevelAcceptanceReport, RepairCandidateId, StateFingerprint};

use super::{
    LnsMemoryReport, LnsRepairStatus, Neighborhood, RepairCandidateEvaluation, ScoreDelta,
};

mod validation;
pub use constraint_solver_model::{
    LnsExplorationPhaseDecision, LnsExplorationPhaseKind, LnsExplorationPhaseValidationError,
    LnsExplorationProbeOutcome, LnsExplorationSequenceKey, LnsExplorationSequenceStepKey,
};

/// Per-step evidence inside one exploration sequence probe.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsExplorationProbeStepReport {
    /// Zero-based step index within the sequence.
    pub step_index: usize,
    /// Zero-based repeat attempt for this operator at this exploration node.
    #[serde(default)]
    pub attempt_index: u32,
    /// Neighborhood evaluated at this step.
    pub neighborhood: Neighborhood,
    /// Authoritative current score before this exploratory step.
    pub pre_repair_score: EvaluatedScore,
    /// Repair/build outcome for this step.
    pub repair_status: LnsRepairStatus,
    /// Whether this step accepted and committed its selected candidate.
    pub accepted: bool,
    /// Acceptance-policy evidence for this step, when repair produced a candidate.
    #[serde(default)]
    pub acceptance: Option<MultiLevelAcceptanceReport>,
    /// Memory evidence for this step, when repair reached memory checks.
    #[serde(default)]
    pub memory: Option<LnsMemoryReport>,
    /// Number of candidate attempts, including stale and explicitly refused trials.
    pub candidate_count: usize,
    /// Complete candidate evaluations retained from this exploratory repair pool.
    #[serde(default)]
    pub candidate_evaluations: Vec<RepairCandidateEvaluation>,
    /// Exact proposal that established the scratch best at this step.
    pub best_promotion_origin: Option<crate::LnsProposalOriginToken>,
    /// Whether this speculative step established a new scratch best.
    pub best_improved: bool,
    /// Candidate selected by this step, when accepted.
    #[serde(default)]
    pub selected_candidate_id: Option<RepairCandidateId>,
    /// Representative candidate used for rejected evidence, when any.
    #[serde(default)]
    pub representative_candidate_id: Option<RepairCandidateId>,
    /// Authoritative domain score after applying this step.
    #[serde(default)]
    pub post_apply_score: Option<EvaluatedScore>,
    /// Score delta from the step's pre-repair score.
    #[serde(default)]
    pub score_delta: Option<ScoreDelta>,
    /// Scratch best score after this exploratory step.
    pub best_score: EvaluatedScore,
}

/// Evidence for one same-root exploration sequence probe.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsExplorationProbeReport {
    /// Phase-local probe index after deterministic ordering/budgeting.
    pub probe_index: usize,
    /// Repeat attempt index for the final step of this probe.
    pub attempt_index: u32,
    /// Stable ordered sequence identity.
    pub sequence_key: LnsExplorationSequenceKey,
    /// Number of operators in the sequence arm.
    pub sequence_depth: usize,
    /// Whether this probe was selected for live commit.
    pub committed: bool,
    /// Final probe outcome.
    pub outcome: LnsExplorationProbeOutcome,
    /// Per-step evidence for evaluated steps.
    pub steps: Vec<LnsExplorationProbeStepReport>,
    /// Final authoritative score when the probe applied at least one step.
    #[serde(default)]
    pub final_score: Option<EvaluatedScore>,
    /// Final fingerprint when the domain supplied one.
    #[serde(default)]
    pub final_fingerprint: Option<StateFingerprint>,
}

/// Typed evidence for one startup/restart exploration phase.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LnsExplorationPhaseReport {
    /// Solver-assigned occurrence ordinal, fixed before phase execution.
    pub phase_instance_ordinal: u64,
    /// Startup or restart phase.
    pub phase_kind: LnsExplorationPhaseKind,
    /// Live LNS iteration at which this phase ran.
    pub iteration: u64,
    /// Root fingerprint shared by every probe.
    #[serde(default)]
    pub root_fingerprint: Option<StateFingerprint>,
    /// Root score shared by every probe.
    pub root_score: EvaluatedScore,
    /// Live run best-so-far immediately before this phase began.
    pub best_so_far_before_phase: EvaluatedScore,
    /// Configured maximum sequence depth.
    pub max_sequence_depth: u8,
    /// Operator attempts per exploration node, including coverage.
    #[serde(default = "default_operator_repeat_attempts")]
    pub operator_repeat_attempts: u32,
    /// Budget applied after mandatory singleton coverage.
    pub non_singleton_probe_budget: u64,
    /// Evaluated probes and phase-local no-continuation evidence.
    pub probes: Vec<LnsExplorationProbeReport>,
    /// Selected probe index, when any.
    #[serde(default)]
    pub selected_probe_index: Option<usize>,
    /// Terminal phase decision.
    pub decision: LnsExplorationPhaseDecision,
}

const fn default_operator_repeat_attempts() -> u32 {
    1
}
