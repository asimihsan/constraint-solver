// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exploration orchestration transfer records.

#![expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "private transfer records cross LNS sibling modules"
)]

use super::super::{
    LnsExplorationPhaseReport, LnsExplorationProbeStepReport, LnsExplorationSequenceKey,
    LnsIterationReport, Neighborhood, NeighborhoodOutcomeKind, memory::LnsMemoryState,
    objective_evidence::StoredObjectiveState,
};
use crate::{
    EvaluatedScore, LnsProposalOccurrenceIdentity, LnsProposalOriginToken, StateFingerprint,
    policy::MultiLevelAcceptancePolicyState,
};

pub(in crate::lns) struct ExplorationPhaseOutcome<StateSnapshot> {
    pub(in crate::lns) report: LnsExplorationPhaseReport,
    pub(in crate::lns) commit: Option<ExplorationPhaseCommit<StateSnapshot>>,
}

pub(in crate::lns) struct ExplorationPhaseCommit<StateSnapshot> {
    pub(in crate::lns) current_score: EvaluatedScore,
    pub(in crate::lns) best_score: EvaluatedScore,
    pub(in crate::lns) best_snapshot:
        Option<crate::lns::final_report::IdentifiedSnapshot<StateSnapshot>>,
    pub(in crate::lns) best_origin: Option<LnsProposalOriginToken>,
    pub(in crate::lns) selected_occurrence: LnsProposalOccurrenceIdentity,
    pub(in crate::lns) acceptance: MultiLevelAcceptancePolicyState,
    pub(in crate::lns) memory: LnsMemoryState,
    pub(in crate::lns) accepted_count_delta: u64,
    pub(in crate::lns) rejected_count_delta: u64,
    pub(in crate::lns) report: LnsIterationReport,
    pub(in crate::lns) feedback_outcome: NeighborhoodOutcomeKind,
    pub(in crate::lns) stop_reason: Option<crate::StopReason>,
}

#[derive(Clone)]
pub(super) struct PhaseScratch<StateSnapshot> {
    pub(super) current_score: EvaluatedScore,
    pub(super) best_score: EvaluatedScore,
    pub(super) best_snapshot: Option<crate::lns::final_report::IdentifiedSnapshot<StateSnapshot>>,
    pub(super) best_origin: Option<LnsProposalOriginToken>,
    pub(super) acceptance: MultiLevelAcceptancePolicyState,
    pub(super) memory: LnsMemoryState,
    pub(super) accepted_count_delta: u64,
    pub(super) rejected_count_delta: u64,
    pub(super) objective_current: Option<StoredObjectiveState>,
    pub(super) objective_best: Option<StoredObjectiveState>,
}

/// State returned by a selected step that produced a restorable snapshot.
#[derive(Clone)]
pub(super) struct SelectedStepSnapshot<StateSnapshot> {
    pub(super) state: StateSnapshot,
    pub(super) occurrence: LnsProposalOccurrenceIdentity,
}

#[derive(Clone)]
pub(super) struct PrefixState<StateSnapshot> {
    pub(super) sequence: Vec<Neighborhood>,
    pub(super) steps: Vec<LnsExplorationProbeStepReport>,
    pub(super) sequence_key: LnsExplorationSequenceKey,
    pub(super) scratch: PhaseScratch<StateSnapshot>,
    pub(super) snapshot: SelectedStepSnapshot<StateSnapshot>,
    pub(super) fingerprint: Option<StateFingerprint>,
    pub(super) final_report: LnsIterationReport,
    pub(super) feedback_outcome: NeighborhoodOutcomeKind,
    pub(super) stop_reason: Option<crate::StopReason>,
    pub(super) attempt_index: u32,
    pub(super) probe_index: usize,
}

pub(super) struct StepEvaluation<StateSnapshot> {
    pub(super) scratch: PhaseScratch<StateSnapshot>,
    pub(super) snapshot: Option<SelectedStepSnapshot<StateSnapshot>>,
    pub(super) fingerprint: Option<StateFingerprint>,
    pub(super) report: LnsIterationReport,
    pub(super) feedback_outcome: NeighborhoodOutcomeKind,
    pub(super) stop_reason: Option<crate::StopReason>,
}
