// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Support helpers for same-root LNS exploration phases.

#[path = "support/install.rs"]
mod install;
#[cfg(test)]
#[path = "support/preflight_tests.rs"]
mod preflight_tests;
#[path = "support/restore.rs"]
mod restore;

pub(super) use install::{TrajectoryInstallError, install_selected_trajectory};
pub(super) use restore::{ExplorationRootRestoreError, restore_root};

use itertools::Itertools as _;
use std::collections::BTreeMap;

use crate::{EvaluatedScore, StateFingerprint};

use super::{ExplorationPhaseOutcome, PhaseInputs, PrefixState};

pub(super) enum ContinuationSamplingError {
    Restore,
    ObjectiveRestore(crate::lns::ExplorationObjectiveRestoreError),
    UnsupportedSelector,
    IdentityIntegerOverflow,
    OperatorSelectionTranscript(crate::OperatorSelectionTranscriptError),
}

impl ContinuationSamplingError {
    pub(super) fn from_restore(restore_error: ExplorationRootRestoreError) -> Self {
        match restore_error {
            ExplorationRootRestoreError::State(_error) => Self::Restore,
            ExplorationRootRestoreError::Objective(objective_error) => {
                Self::ObjectiveRestore(objective_error)
            }
        }
    }
}

pub(super) struct PendingArm<StateSnapshot> {
    prefix: PrefixState<StateSnapshot>,
    next: AttemptedNeighborhood,
    sequence_key: LnsExplorationSequenceKey,
}

impl<StateSnapshot> PendingArm<StateSnapshot> {
    pub(super) const fn new(
        prefix: PrefixState<StateSnapshot>,
        next: AttemptedNeighborhood,
        sequence_key: LnsExplorationSequenceKey,
    ) -> Self {
        Self {
            prefix,
            next,
            sequence_key,
        }
    }

    pub(super) fn into_parts(
        self,
    ) -> (
        PrefixState<StateSnapshot>,
        AttemptedNeighborhood,
        LnsExplorationSequenceKey,
    ) {
        (self.prefix, self.next, self.sequence_key)
    }

    pub(super) const fn sequence_key(&self) -> &LnsExplorationSequenceKey {
        &self.sequence_key
    }

    pub(super) const fn producing_visit(&self) -> Option<&crate::PendingNeighborhoodOperatorVisit> {
        self.next.producing_visit()
    }
}
use crate::lns::{
    LnsExplorationPhaseDecision, LnsExplorationPhaseReport, LnsExplorationProbeOutcome,
    LnsExplorationProbeReport, LnsExplorationProbeStepReport, LnsExplorationSequenceKey,
    LnsExplorationSequenceStepKey, LnsIterationReport, LnsRepairStatus, Neighborhood,
    orchestrator::with_selector_identity,
};

pub(super) fn sorted_frontier<StateSnapshot>(
    frontier: &[PrefixState<StateSnapshot>],
) -> Vec<&PrefixState<StateSnapshot>> {
    frontier
        .iter()
        .sorted_by(|left, right| {
            left.sequence_key
                .cmp(&right.sequence_key)
                .then_with(|| left.probe_index.cmp(&right.probe_index))
        })
        .collect_vec()
}

pub(super) fn normalize_candidates(
    candidates: Vec<Neighborhood>,
    producing_visits: Vec<crate::PendingNeighborhoodOperatorVisit>,
    selector_id: &str,
) -> Vec<AttemptedNeighborhood> {
    let mut attempts_by_key = BTreeMap::new();
    let mut visits = producing_visits
        .into_iter()
        .map(Some)
        .chain(std::iter::repeat(None));
    candidates
        .into_iter()
        .map(|candidate| {
            (
                with_selector_identity(candidate, selector_id),
                visits.next().flatten(),
            )
        })
        .map(|candidate_with_visit| {
            let (candidate, visit) = candidate_with_visit;
            (
                base_sequence_key(std::slice::from_ref(&candidate)),
                candidate,
                visit,
            )
        })
        .sorted_by(|left, right| left.0.cmp(&right.0))
        .map(|(key, neighborhood, producing_visit)| {
            let attempt_index = attempts_by_key.entry(key).or_insert(0);
            let attempted =
                AttemptedNeighborhood::new(neighborhood, *attempt_index, producing_visit);
            *attempt_index = attempt_index.saturating_add(1);
            attempted
        })
        .collect()
}

#[derive(Clone)]
pub(super) struct AttemptedNeighborhood {
    neighborhood: Neighborhood,
    attempt_index: u32,
    producing_visit: Option<crate::PendingNeighborhoodOperatorVisit>,
}

impl AttemptedNeighborhood {
    const fn new(
        neighborhood: Neighborhood,
        attempt_index: u32,
        producing_visit: Option<crate::PendingNeighborhoodOperatorVisit>,
    ) -> Self {
        Self {
            neighborhood,
            attempt_index,
            producing_visit,
        }
    }

    pub(super) const fn attempt_index(&self) -> u32 {
        self.attempt_index
    }

    pub(super) const fn neighborhood(&self) -> &Neighborhood {
        &self.neighborhood
    }

    pub(super) const fn producing_visit(&self) -> Option<&crate::PendingNeighborhoodOperatorVisit> {
        self.producing_visit.as_ref()
    }

    pub(super) fn into_parts(
        self,
    ) -> (
        Neighborhood,
        u32,
        Option<crate::PendingNeighborhoodOperatorVisit>,
    ) {
        (self.neighborhood, self.attempt_index, self.producing_visit)
    }
}

pub(super) fn base_sequence_key(sequence: &[Neighborhood]) -> LnsExplorationSequenceKey {
    LnsExplorationSequenceKey {
        steps: sequence
            .iter()
            .map(|neighborhood| sequence_step_key(neighborhood, 0))
            .collect(),
    }
}

pub(super) fn sequence_key_with_attempts(
    sequence: &[Neighborhood],
    attempts: &[u32],
) -> LnsExplorationSequenceKey {
    assert_eq!(
        sequence.len(),
        attempts.len(),
        "exploration sequence attempt indexes must match the sequence depth"
    );
    LnsExplorationSequenceKey {
        steps: sequence
            .iter()
            .zip(attempts)
            .map(|(neighborhood, attempt)| sequence_step_key(neighborhood, *attempt))
            .collect(),
    }
}

fn sequence_step_key(
    neighborhood: &Neighborhood,
    attempt_index: u32,
) -> LnsExplorationSequenceStepKey {
    let base = neighborhood
        .selected_operator_id()
        .map_or_else(|| neighborhood.name.clone(), |id| id.as_str().to_owned());
    LnsExplorationSequenceStepKey::new(base, attempt_index)
}

pub(super) fn step_report(
    step_index: usize,
    attempt_index: u32,
    report: &LnsIterationReport,
) -> LnsExplorationProbeStepReport {
    LnsExplorationProbeStepReport {
        step_index,
        attempt_index,
        neighborhood: report.neighborhood.clone(),
        pre_repair_score: report.pre_repair_score.clone(),
        repair_status: report.repair_status.clone(),
        accepted: report.accepted,
        acceptance: report.acceptance.clone(),
        memory: report.memory.clone(),
        candidate_count: report.candidate_evaluations.len(),
        candidate_evaluations: report.candidate_evaluations.clone(),
        best_promotion_origin: report.best_promotion_origin.clone(),
        best_improved: report.best_improved,
        selected_candidate_id: report.selected_candidate_id.clone(),
        representative_candidate_id: report.representative_candidate_id.clone(),
        post_apply_score: report.post_apply_score.clone(),
        score_delta: report.score_delta.clone(),
        best_score: report.best_score.clone(),
    }
}

pub(super) fn probe_report(
    probe_index: usize,
    key: LnsExplorationSequenceKey,
    sequence: &[Neighborhood],
    steps: &[LnsExplorationProbeStepReport],
    final_fingerprint: Option<StateFingerprint>,
    outcome: LnsExplorationProbeOutcome,
) -> LnsExplorationProbeReport {
    let attempt_index = steps.last().map_or(0, |step| step.attempt_index);
    LnsExplorationProbeReport {
        probe_index,
        attempt_index,
        sequence_key: key,
        sequence_depth: sequence.len(),
        committed: false,
        outcome,
        steps: steps.to_vec(),
        final_score: steps.last().and_then(|step| step.post_apply_score.clone()),
        final_fingerprint,
    }
}

pub(super) fn no_continuation_probe<StateSnapshot>(
    probe_index: usize,
    prefix: &PrefixState<StateSnapshot>,
) -> LnsExplorationProbeReport {
    LnsExplorationProbeReport {
        probe_index,
        attempt_index: prefix.attempt_index,
        sequence_key: prefix.sequence_key.clone(),
        sequence_depth: prefix.sequence.len(),
        committed: false,
        outcome: LnsExplorationProbeOutcome::NoContinuation,
        steps: prefix.steps.clone(),
        final_score: Some(prefix.scratch.current_score.clone()),
        final_fingerprint: prefix.fingerprint.clone(),
    }
}

pub(super) const fn outcome_for_step(report: &LnsIterationReport) -> LnsExplorationProbeOutcome {
    if report.accepted {
        return LnsExplorationProbeOutcome::Accepted;
    }
    match &report.repair_status {
        LnsRepairStatus::Built {
            outcome: crate::LnsBuiltRepairStatus::Repaired,
            ..
        } => LnsExplorationProbeOutcome::Rejected,
        LnsRepairStatus::Built {
            outcome: crate::LnsBuiltRepairStatus::Infeasible { .. },
            ..
        } => LnsExplorationProbeOutcome::Infeasible,
        LnsRepairStatus::Built {
            outcome:
                crate::LnsBuiltRepairStatus::Unsupported { .. }
                | crate::LnsBuiltRepairStatus::InvalidBatch { .. },
            ..
        } => LnsExplorationProbeOutcome::Unsupported,
        LnsRepairStatus::BuildFailed { .. } => LnsExplorationProbeOutcome::BuildFailed,
        LnsRepairStatus::Built {
            outcome: crate::LnsBuiltRepairStatus::Timeout,
            ..
        } => LnsExplorationProbeOutcome::Timeout,
    }
}

pub(super) fn phase_report(
    inputs: PhaseInputs<'_>,
    root_fingerprint: Option<StateFingerprint>,
    root_score: EvaluatedScore,
    probes: Vec<LnsExplorationProbeReport>,
    selected_probe_index: Option<usize>,
    decision: LnsExplorationPhaseDecision,
) -> LnsExplorationPhaseReport {
    LnsExplorationPhaseReport {
        phase_instance_ordinal: inputs.phase_instance_ordinal,
        phase_kind: inputs.request.kind,
        iteration: inputs.iteration,
        root_fingerprint,
        root_score,
        best_so_far_before_phase: inputs.best_score.clone(),
        max_sequence_depth: inputs.request.max_sequence_depth,
        operator_repeat_attempts: inputs.request.operator_repeat_attempts,
        non_singleton_probe_budget: inputs.request.non_singleton_probe_budget,
        probes,
        selected_probe_index,
        decision,
    }
}

pub(super) fn terminal_report<StateSnapshot>(
    inputs: PhaseInputs<'_>,
    root_fingerprint: Option<StateFingerprint>,
    root_score: EvaluatedScore,
    decision: LnsExplorationPhaseDecision,
) -> ExplorationPhaseOutcome<StateSnapshot> {
    ExplorationPhaseOutcome {
        report: phase_report(
            inputs,
            root_fingerprint,
            root_score,
            Vec::new(),
            None,
            decision,
        ),
        commit: None,
    }
}

pub(super) fn uncommitted_after_restore<StateSnapshot>(
    restored: Result<(), ExplorationRootRestoreError>,
    inputs: PhaseInputs<'_>,
    root_fingerprint: StateFingerprint,
    root_score: EvaluatedScore,
    probes: Vec<LnsExplorationProbeReport>,
    requested_decision: LnsExplorationPhaseDecision,
) -> Result<ExplorationPhaseOutcome<StateSnapshot>, crate::LnsRunError> {
    let decision = match restored {
        Ok(()) => requested_decision,
        Err(ExplorationRootRestoreError::State(_)) => LnsExplorationPhaseDecision::RestoreFailed,
        Err(ExplorationRootRestoreError::Objective(error)) => return Err(error.into()),
    };
    Ok(ExplorationPhaseOutcome {
        report: phase_report(
            inputs,
            Some(root_fingerprint),
            root_score,
            probes,
            None,
            decision,
        ),
        commit: None,
    })
}

pub(super) fn restore_failed_report<StateSnapshot>(
    inputs: PhaseInputs<'_>,
    root_fingerprint: Option<StateFingerprint>,
    root_score: EvaluatedScore,
    probes: Vec<LnsExplorationProbeReport>,
) -> ExplorationPhaseOutcome<StateSnapshot> {
    ExplorationPhaseOutcome {
        report: phase_report(
            inputs,
            root_fingerprint,
            root_score,
            probes,
            None,
            LnsExplorationPhaseDecision::RestoreFailed,
        ),
        commit: None,
    }
}

pub(super) fn select_winner<StateSnapshot>(
    accepted_prefixes: &[PrefixState<StateSnapshot>],
) -> Option<&PrefixState<StateSnapshot>> {
    accepted_prefixes
        .iter()
        .min_by(|left, right| winner_rank(left).cmp(&winner_rank(right)))
}

fn winner_rank<StateSnapshot>(
    prefix: &PrefixState<StateSnapshot>,
) -> (&[i64], usize, &LnsExplorationSequenceKey, u32, usize) {
    (
        prefix.scratch.current_score.score.values(),
        prefix.sequence.len(),
        &prefix.sequence_key,
        prefix.attempt_index,
        prefix.probe_index,
    )
}
