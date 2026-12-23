// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Structural validation for same-root exploration phase reports.

use std::collections::BTreeSet;

use constraint_solver_model::exploration_phase_validation::{
    AssignmentPosition, AttemptOutsideCoverage, CandidateCountMismatch, CandidatePosition,
    EmptyProbeDecision, InvalidCandidateRank, PhaseDecisionMismatchOperands, ProbeIndexMismatch,
    ProbePosition, ProbeSequenceShape, ProbeStepPosition, SelectedProbePosition, StepIndexMismatch,
    UnexpectedProbeDecision,
};

use crate::{
    RepairCandidateEvaluationOutcome, RepairFingerprintStatus,
    lns::{LnsExplorationProbeOutcome, LnsRepairStatus},
};

use super::{
    LnsExplorationPhaseDecision, LnsExplorationPhaseReport, LnsExplorationPhaseValidationError,
    LnsExplorationProbeReport,
};

const _: () = assert!(
    usize::BITS <= u64::BITS,
    "phase evidence requires exact u64 index conversion"
);

#[expect(
    clippy::as_conversions,
    reason = "the target-width assertion proves exact widening"
)]
const fn portable(value: usize) -> u64 {
    value as u64
}

impl LnsExplorationPhaseReport {
    /// Validates this report's phase-local structural and terminal invariants.
    ///
    /// The check is pure and behavior-neutral: it never reorders, mutates, or
    /// infers evidence. A successful result establishes only the trust boundary
    /// documented on [`LnsExplorationPhaseValidationError`].
    pub fn validate(&self) -> Result<(), LnsExplorationPhaseValidationError> {
        let presence_error = if self.probes.is_empty() {
            EmptyProbeDecision::new(self.decision)
                .map(|cause| LnsExplorationPhaseValidationError::EmptyProbes(cause.into()))
        } else {
            UnexpectedProbeDecision::new(self.decision)
                .map(|cause| LnsExplorationPhaseValidationError::UnexpectedProbes(cause.into()))
        };
        if let Some(error) = presence_error {
            return Err(error);
        }
        for (expected, probe) in self.probes.iter().enumerate() {
            if let Some(cause) =
                ProbeIndexMismatch::new(portable(expected), portable(probe.probe_index))
            {
                return Err(LnsExplorationPhaseValidationError::ProbeIndexOrder(
                    cause.into(),
                ));
            }
            self.validate_probe(probe)?;
        }
        let committed = self
            .probes
            .iter()
            .filter(|probe| probe.committed)
            .collect::<Vec<_>>();
        if let Some(index) = self.selected_probe_index
            && index >= self.probes.len()
        {
            return Err(LnsExplorationPhaseValidationError::SelectedProbeOutOfRange(
                SelectedProbePosition {
                    index: portable(index),
                }
                .into(),
            ));
        }
        self.validate_decision(&committed)
    }

    fn validate_decision(
        &self,
        committed: &[&LnsExplorationProbeReport],
    ) -> Result<(), LnsExplorationPhaseValidationError> {
        match self.decision {
            LnsExplorationPhaseDecision::CommittedProbe => {
                if committed.len() != 1
                    || self.selected_probe_index != Some(committed[0].probe_index)
                    || !committed
                        .iter()
                        .all(|probe| probe.outcome == LnsExplorationProbeOutcome::Committed)
                {
                    return Err(LnsExplorationPhaseValidationError::DecisionMismatch(
                        PhaseDecisionMismatchOperands.into(),
                    ));
                }
            }
            LnsExplorationPhaseDecision::NoAcceptedProbe => {
                if !committed.is_empty()
                    || self.selected_probe_index.is_some()
                    || self.probes.iter().any(|probe| {
                        matches!(
                            probe.outcome,
                            LnsExplorationProbeOutcome::Accepted
                                | LnsExplorationProbeOutcome::Committed
                                | LnsExplorationProbeOutcome::NoContinuation
                        )
                    })
                {
                    return Err(LnsExplorationPhaseValidationError::DecisionMismatch(
                        PhaseDecisionMismatchOperands.into(),
                    ));
                }
            }
            LnsExplorationPhaseDecision::NoRestorableAcceptedProbe => {
                if !committed.is_empty()
                    || self.selected_probe_index.is_some()
                    || !self
                        .probes
                        .iter()
                        .any(|probe| probe.outcome == LnsExplorationProbeOutcome::Accepted)
                {
                    return Err(LnsExplorationPhaseValidationError::DecisionMismatch(
                        PhaseDecisionMismatchOperands.into(),
                    ));
                }
            }
            LnsExplorationPhaseDecision::UnsupportedContinuation => {
                let expanded = self
                    .probes
                    .iter()
                    .filter(|probe| {
                        probe.sequence_depth > 1
                            && probe.outcome != LnsExplorationProbeOutcome::NoContinuation
                    })
                    .count();
                let budget = usize::try_from(self.non_singleton_probe_budget).unwrap_or(usize::MAX);
                let expandable_prefix = self.probes.iter().any(|probe| {
                    probe.outcome == LnsExplorationProbeOutcome::Accepted
                        && probe.sequence_depth < usize::from(self.max_sequence_depth)
                });
                if !committed.is_empty()
                    || self.selected_probe_index.is_some()
                    || !expandable_prefix
                    || expanded >= budget
                {
                    return Err(LnsExplorationPhaseValidationError::DecisionMismatch(
                        PhaseDecisionMismatchOperands.into(),
                    ));
                }
            }
            LnsExplorationPhaseDecision::UnsupportedSelector
            | LnsExplorationPhaseDecision::SnapshotUnavailable
            | LnsExplorationPhaseDecision::FingerprintUnavailable
            | LnsExplorationPhaseDecision::RestoreFailed
            | LnsExplorationPhaseDecision::NoEligibleProbes => {
                if !committed.is_empty() || self.selected_probe_index.is_some() {
                    return Err(LnsExplorationPhaseValidationError::DecisionMismatch(
                        PhaseDecisionMismatchOperands.into(),
                    ));
                }
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "validation keeps the phase trusted-boundary contract atomic"
    )]
    fn validate_probe(
        &self,
        probe: &LnsExplorationProbeReport,
    ) -> Result<(), LnsExplorationPhaseValidationError> {
        let key_steps = probe.sequence_key.steps.len();
        let report_steps = probe.steps.len();
        if probe.sequence_depth != key_steps
            || probe.sequence_depth != report_steps
            || probe.sequence_depth == 0
            || probe.sequence_depth > usize::from(self.max_sequence_depth)
        {
            return Err(LnsExplorationPhaseValidationError::SequenceShape(
                ProbeSequenceShape {
                    probe_index: portable(probe.probe_index),
                    sequence_depth: portable(probe.sequence_depth),
                    key_steps: portable(key_steps),
                    report_steps: portable(report_steps),
                }
                .into(),
            ));
        }
        for (expected, (key, step)) in probe
            .sequence_key
            .steps
            .iter()
            .zip(&probe.steps)
            .enumerate()
        {
            let probe_index = portable(probe.probe_index);
            let step_index = portable(expected);
            if let Some(cause) =
                StepIndexMismatch::new(probe_index, step_index, portable(step.step_index))
            {
                return Err(LnsExplorationPhaseValidationError::StepIndexOrder(
                    cause.into(),
                ));
            }
            let expected_identity = step.neighborhood.selected_operator_id().map_or_else(
                || step.neighborhood.name.clone(),
                |id| id.as_str().to_owned(),
            );
            if key.identity != expected_identity || key.attempt_index != step.attempt_index {
                return Err(LnsExplorationPhaseValidationError::AttemptIdentity(
                    ProbeStepPosition {
                        probe_index,
                        step_index,
                    }
                    .into(),
                ));
            }
            if let Some(cause) = AttemptOutsideCoverage::new(
                probe_index,
                step_index,
                step.attempt_index,
                self.operator_repeat_attempts,
            ) {
                return Err(LnsExplorationPhaseValidationError::AttemptOutOfRange(
                    cause.into(),
                ));
            }
            if let Some(cause) = CandidateCountMismatch::new(
                probe_index,
                step_index,
                portable(step.candidate_count),
                portable(step.candidate_evaluations.len()),
            ) {
                return Err(LnsExplorationPhaseValidationError::CandidateCountMismatch(
                    cause.into(),
                ));
            }
            let repaired = matches!(
                step.repair_status,
                LnsRepairStatus::Built {
                    outcome: crate::LnsBuiltRepairStatus::Repaired,
                    ..
                }
            );
            if repaired == step.candidate_evaluations.is_empty() || (step.accepted && !repaired) {
                return Err(
                    LnsExplorationPhaseValidationError::RepairStatusCandidateMismatch(
                        ProbeStepPosition {
                            probe_index,
                            step_index,
                        }
                        .into(),
                    ),
                );
            }
            let mut candidate_ids = BTreeSet::new();
            let mut assignment_fingerprints = BTreeSet::new();
            let mut previous_rank = None;
            for candidate in &step.candidate_evaluations {
                if candidate.proposal_origin.candidate_id != candidate.candidate_id
                    || candidate.proposal_origin.assignment_fingerprint
                        != candidate.assignment_fingerprint
                    || candidate.proposal_origin.repair_pool_rank != candidate.repair_pool_rank
                {
                    return Err(
                        LnsExplorationPhaseValidationError::CandidateOriginIdentityMismatch(
                            CandidatePosition {
                                probe_index,
                                step_index,
                                candidate_id: candidate.candidate_id.clone(),
                            }
                            .into(),
                        ),
                    );
                }
                if let Some(cause) = InvalidCandidateRank::from_observation(
                    probe_index,
                    step_index,
                    previous_rank,
                    candidate.repair_pool_rank,
                ) {
                    return Err(LnsExplorationPhaseValidationError::CandidateRankOrder(
                        cause.into(),
                    ));
                }
                previous_rank = Some(candidate.repair_pool_rank);
                if !candidate_ids.insert(candidate.candidate_id.clone()) {
                    return Err(LnsExplorationPhaseValidationError::DuplicateCandidateId(
                        CandidatePosition {
                            probe_index,
                            step_index,
                            candidate_id: candidate.candidate_id.clone(),
                        }
                        .into(),
                    ));
                }
                if !assignment_fingerprints.insert(candidate.assignment_fingerprint.clone()) {
                    return Err(
                        LnsExplorationPhaseValidationError::DuplicateAssignmentFingerprint(
                            AssignmentPosition {
                                probe_index,
                                step_index,
                                assignment_fingerprint: candidate.assignment_fingerprint.clone(),
                            }
                            .into(),
                        ),
                    );
                }
            }
            if let Some(candidate_id) = &step.representative_candidate_id
                && !candidate_ids.contains(candidate_id)
            {
                return Err(
                    LnsExplorationPhaseValidationError::RepresentativeCandidateMissing(
                        CandidatePosition {
                            probe_index,
                            step_index,
                            candidate_id: candidate_id.clone(),
                        }
                        .into(),
                    ),
                );
            }
            let selected = step
                .candidate_evaluations
                .iter()
                .filter(|candidate| candidate.selected())
                .collect::<Vec<_>>();
            if selected.len() > 1
                || step
                    .selected_candidate_id
                    .as_ref()
                    .is_some_and(|id| selected.len() != 1 || &selected[0].candidate_id != id)
                || (step.selected_candidate_id.is_some() != (selected.len() == 1))
                || (step.accepted != (selected.len() == 1))
            {
                return Err(
                    LnsExplorationPhaseValidationError::CandidateSelectionMismatch(
                        ProbeStepPosition {
                            probe_index,
                            step_index,
                        }
                        .into(),
                    ),
                );
            }
            if step.selected_candidate_id.is_some()
                && step.selected_candidate_id != step.representative_candidate_id
            {
                return Err(
                    LnsExplorationPhaseValidationError::SelectedRepresentativeMismatch(
                        ProbeStepPosition {
                            probe_index,
                            step_index,
                        }
                        .into(),
                    ),
                );
            }
            if let Some(candidate) = selected.first()
                && (candidate.outcome() != RepairCandidateEvaluationOutcome::Viable
                    || matches!(
                        candidate.fingerprint_status,
                        RepairFingerprintStatus::Stale { .. }
                    ))
            {
                return Err(
                    LnsExplorationPhaseValidationError::SelectedCandidateNotViable(
                        CandidatePosition {
                            probe_index,
                            step_index,
                            candidate_id: candidate.candidate_id.clone(),
                        }
                        .into(),
                    ),
                );
            }
        }
        if probe.attempt_index != probe.steps.last().map_or(0, |step| step.attempt_index) {
            return Err(LnsExplorationPhaseValidationError::TerminalAttemptMismatch(
                ProbePosition {
                    probe_index: portable(probe.probe_index),
                }
                .into(),
            ));
        }
        let Some(final_step) = probe.steps.last() else {
            return Ok(());
        };
        if matches!(
            probe.outcome,
            LnsExplorationProbeOutcome::Committed | LnsExplorationProbeOutcome::NoContinuation
        ) && probe.steps.iter().any(|step| !step.accepted)
        {
            return Err(
                LnsExplorationPhaseValidationError::TerminalAcceptanceMismatch(
                    ProbePosition {
                        probe_index: portable(probe.probe_index),
                    }
                    .into(),
                ),
            );
        }
        let expected_outcome = if final_step.accepted {
            LnsExplorationProbeOutcome::Accepted
        } else {
            match &final_step.repair_status {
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
        };
        if probe.outcome != LnsExplorationProbeOutcome::NoContinuation
            && probe.outcome != LnsExplorationProbeOutcome::Committed
            && probe.outcome != expected_outcome
        {
            return Err(LnsExplorationPhaseValidationError::OutcomeMismatch(
                ProbePosition {
                    probe_index: portable(probe.probe_index),
                }
                .into(),
            ));
        }
        if probe.committed != (probe.outcome == LnsExplorationProbeOutcome::Committed) {
            return Err(LnsExplorationPhaseValidationError::CommittedProbeMismatch(
                ProbePosition {
                    probe_index: portable(probe.probe_index),
                }
                .into(),
            ));
        }
        Ok(())
    }
}
