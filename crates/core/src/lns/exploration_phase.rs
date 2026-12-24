// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Same-root LNS exploration phase orchestration.

#[path = "exploration_phase/continuation.rs"]
mod continuation;
#[path = "exploration_phase/evaluate.rs"]
mod evaluate;
#[path = "exploration_phase/inputs.rs"]
mod inputs;
#[path = "exploration_phase/selection.rs"]
mod selection;
mod support;
#[path = "exploration_phase/types.rs"]
mod types;

use crate::{EvaluatedScore, LnsLifecycleObserver, StateFingerprint, repair::RepairBatchBackend};

use super::{
    LnsExplorationPhaseDecision, LnsExplorationProbeOutcome, LnsExplorationProbeReport,
    objective_evidence::ObjectiveRuntimeAuthority, orchestrator::LnsProblem,
};

use continuation::sample_continuations;
use evaluate::evaluate_step;
pub(super) use inputs::PhaseInputs;
use support::{
    ContinuationSamplingError, ExplorationRootRestoreError, TrajectoryInstallError,
    install_selected_trajectory, normalize_candidates, outcome_for_step, phase_report,
    probe_report, restore_failed_report, restore_root, select_winner, sequence_key_with_attempts,
    step_report, terminal_report, uncommitted_after_restore,
};
use types::{
    ExplorationPhaseCommit, ExplorationPhaseOutcome, PhaseScratch, PrefixState, StepEvaluation,
};

pub(super) fn phase_instance_ordinal(count: usize) -> Result<u64, crate::lns::LnsRunError> {
    checked_ordinal(count)
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "same-root sweep keeps lifecycle and objective authority explicit in one place"
)]
pub(super) fn run_exploration_phase<P, S, B>(
    problem: &mut P,
    selector: &mut S,
    backend: &B,
    inputs: PhaseInputs<'_>,
    observer: &mut dyn LnsLifecycleObserver,
    evidence_enabled: bool,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
    mut refinement_runtime: Option<
        &mut super::operator_lifecycle::ProposalRefinementRuntime<'_, P>,
    >,
    phase_root_runtime: Option<
        &mut super::phase_root_observation::PhaseRootObservationRuntime<'_, '_, P>,
    >,
) -> Result<ExplorationPhaseOutcome<P::StateSnapshot>, crate::lns::LnsRunError>
where
    P: LnsProblem,
    S: crate::DecisionEvidenceBoundedSelector<P>,
    B: RepairBatchBackend,
{
    let root_score = inputs.current_score.clone();
    let Some(root_snapshot) = problem.snapshot_state() else {
        return Ok(terminal_report(
            inputs,
            None,
            root_score,
            LnsExplorationPhaseDecision::SnapshotUnavailable,
        ));
    };
    let Some(root_fingerprint) = problem.state_fingerprint() else {
        return Ok(terminal_report(
            inputs,
            None,
            root_score,
            LnsExplorationPhaseDecision::FingerprintUnavailable,
        ));
    };

    let root_selection = selection::exploration_root_sweep(
        selector,
        problem,
        &selection::ExplorationSweepContext::new(
            inputs.iteration,
            inputs.seed,
            inputs.request.operator_repeat_attempts,
            evidence_enabled,
            inputs.request.kind,
            inputs.phase_instance_ordinal,
        ),
        observer,
        phase_root_runtime,
        (&root_score, &root_fingerprint),
    )?;
    let (raw_root_candidate_result, root_visit_ids) = root_selection.into_parts();
    let Some(raw_root_candidates) = raw_root_candidate_result else {
        return Ok(terminal_report(
            inputs,
            Some(root_fingerprint),
            root_score,
            LnsExplorationPhaseDecision::UnsupportedSelector,
        ));
    };
    let root_candidates =
        normalize_candidates(raw_root_candidates, root_visit_ids, selector.selector_id());
    if root_candidates.is_empty() {
        return Ok(terminal_report(
            inputs,
            Some(root_fingerprint),
            root_score,
            LnsExplorationPhaseDecision::NoEligibleProbes,
        ));
    }

    let mut probes = Vec::new();
    let mut prefixes = Vec::new();
    let base_scratch = PhaseScratch {
        current_score: inputs.current_score.clone(),
        best_score: inputs.best_score.clone(),
        best_snapshot: None,
        best_origin: None,
        acceptance: inputs.acceptance.clone(),
        memory: inputs.memory.clone(),
        accepted_count_delta: 0,
        rejected_count_delta: 0,
        objective_current: objective_authority.current_pair(),
        objective_best: objective_authority.best_pair(),
    };
    for attempted in root_candidates {
        let (neighborhood, attempt_index, producing_visit) = attempted.into_parts();
        let probe_index = probes.len();
        match restore_root(
            problem,
            root_snapshot.clone(),
            &root_score,
            Some(&root_fingerprint),
            base_scratch.objective_current.as_ref(),
            base_scratch.objective_best.as_ref(),
            inputs.request.kind,
            inputs.phase_instance_ordinal,
            Some(checked_ordinal(probe_index)?),
            inputs.iteration,
            observer,
            objective_authority,
        ) {
            Ok(()) => {}
            Err(ExplorationRootRestoreError::Objective(error)) => return Err(error.into()),
            Err(ExplorationRootRestoreError::State(_error)) => {
                return Ok(restore_failed_report(
                    inputs,
                    Some(root_fingerprint),
                    root_score,
                    probes,
                ));
            }
        }
        let sequence = vec![neighborhood];
        let attempt_indices = vec![attempt_index];
        let step = evaluate_step(
            problem,
            selector,
            backend,
            &inputs,
            base_scratch.clone(),
            &sequence[0],
            checked_ordinal(probe_index)?,
            0,
            observer,
            producing_visit,
            objective_authority,
            refinement_runtime.as_deref_mut(),
        )?;
        let step_report = step_report(0, attempt_index, &step.report);
        let outcome = outcome_for_step(&step.report);
        let probe = probe_report(
            probe_index,
            sequence_key_with_attempts(&sequence, &attempt_indices),
            &sequence,
            &[step_report],
            step.fingerprint.clone(),
            outcome,
        );
        if let Some(snapshot) = step.snapshot {
            prefixes.push(PrefixState {
                sequence,
                steps: probe.steps.clone(),
                sequence_key: probe.sequence_key.clone(),
                scratch: step.scratch,
                snapshot,
                fingerprint: step.fingerprint,
                final_report: step.report,
                feedback_outcome: step.feedback_outcome,
                stop_reason: step.stop_reason,
                attempt_index,
                probe_index,
            });
        }
        probes.push(probe);
    }

    let mut accepted_prefixes = prefixes.clone();
    let mut remaining_budget = inputs.request.non_singleton_probe_budget;
    let max_depth = usize::from(inputs.request.max_sequence_depth);
    let mut frontier = prefixes.clone();
    for depth in 2..=max_depth {
        if remaining_budget == 0 || frontier.is_empty() {
            break;
        }
        let pending = match sample_continuations(
            problem,
            selector,
            &inputs,
            &root_snapshot,
            &root_fingerprint,
            &frontier,
            &mut probes,
            remaining_budget,
            depth,
            observer,
            evidence_enabled,
            base_scratch.objective_current.as_ref(),
            base_scratch.objective_best.as_ref(),
            objective_authority,
        ) {
            Ok(pending) => pending,
            Err(ContinuationSamplingError::UnsupportedSelector) => {
                let restore_result = restore_root(
                    problem,
                    root_snapshot.clone(),
                    &root_score,
                    Some(&root_fingerprint),
                    base_scratch.objective_current.as_ref(),
                    base_scratch.objective_best.as_ref(),
                    inputs.request.kind,
                    inputs.phase_instance_ordinal,
                    None,
                    inputs.iteration,
                    observer,
                    objective_authority,
                );
                return uncommitted_after_restore(
                    restore_result,
                    inputs,
                    root_fingerprint,
                    root_score,
                    probes,
                    LnsExplorationPhaseDecision::UnsupportedContinuation,
                );
            }
            Err(ContinuationSamplingError::ObjectiveRestore(error)) => return Err(error.into()),
            Err(ContinuationSamplingError::Restore) => {
                return Ok(restore_failed_report(
                    inputs,
                    Some(root_fingerprint),
                    root_score,
                    probes,
                ));
            }
            Err(ContinuationSamplingError::IdentityIntegerOverflow) => {
                return Err(crate::lns::LnsRunError::IdentityIntegerOverflow);
            }
            Err(ContinuationSamplingError::OperatorSelectionTranscript(error)) => {
                return Err(error.into());
            }
        };

        let mut next_frontier = Vec::new();
        for arm in pending {
            let (prefix, next, sequence_key) = arm.into_parts();
            let (next_neighborhood, next_attempt_index, producing_visit) = next.into_parts();
            if remaining_budget == 0 {
                break;
            }
            remaining_budget = remaining_budget.saturating_sub(1);
            let probe_index = probes.len();
            match restore_root(
                problem,
                prefix.snapshot.state.clone(),
                &prefix.scratch.current_score,
                prefix.fingerprint.as_ref(),
                prefix.scratch.objective_current.as_ref(),
                prefix.scratch.objective_best.as_ref(),
                inputs.request.kind,
                inputs.phase_instance_ordinal,
                Some(checked_ordinal(prefix.probe_index)?),
                inputs.iteration,
                observer,
                objective_authority,
            ) {
                Ok(()) => {}
                Err(ExplorationRootRestoreError::Objective(error)) => return Err(error.into()),
                Err(ExplorationRootRestoreError::State(_error)) => {
                    return Ok(restore_failed_report(
                        inputs,
                        Some(root_fingerprint),
                        root_score,
                        probes,
                    ));
                }
            }
            let step = evaluate_step(
                problem,
                selector,
                backend,
                &inputs,
                prefix.scratch.clone(),
                &next_neighborhood,
                checked_ordinal(probe_index)?,
                checked_ordinal(prefix.sequence.len())?,
                observer,
                producing_visit,
                objective_authority,
                refinement_runtime.as_deref_mut(),
            )?;
            let mut sequence = prefix.sequence.clone();
            sequence.push(next_neighborhood);
            let mut steps = prefix.steps.clone();
            steps.push(step_report(steps.len(), next_attempt_index, &step.report));
            let probe = probe_report(
                probe_index,
                sequence_key,
                &sequence,
                &steps,
                step.fingerprint.clone(),
                outcome_for_step(&step.report),
            );
            if let Some(snapshot) = step.snapshot {
                next_frontier.push(PrefixState {
                    sequence,
                    steps: probe.steps.clone(),
                    sequence_key: probe.sequence_key.clone(),
                    scratch: step.scratch,
                    snapshot,
                    fingerprint: step.fingerprint,
                    final_report: step.report,
                    feedback_outcome: step.feedback_outcome,
                    stop_reason: step.stop_reason,
                    attempt_index: next_attempt_index,
                    probe_index,
                });
            }
            probes.push(probe);
        }
        accepted_prefixes.extend(next_frontier.iter().cloned());
        frontier = next_frontier;
    }

    finalize_phase(
        problem,
        PhaseFinalization {
            inputs,
            root_snapshot,
            root_score,
            root_fingerprint,
            base_scratch: &base_scratch,
            accepted_prefixes: &accepted_prefixes,
            probes,
        },
        observer,
        objective_authority,
    )
}

struct PhaseFinalization<'inputs, 'phase, Snapshot> {
    inputs: PhaseInputs<'inputs>,
    root_snapshot: Snapshot,
    root_score: EvaluatedScore,
    root_fingerprint: StateFingerprint,
    base_scratch: &'phase PhaseScratch<Snapshot>,
    accepted_prefixes: &'phase [PrefixState<Snapshot>],
    probes: Vec<LnsExplorationProbeReport>,
}

fn finalize_phase<P: LnsProblem>(
    problem: &mut P,
    phase: PhaseFinalization<'_, '_, P::StateSnapshot>,
    observer: &mut dyn LnsLifecycleObserver,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<ExplorationPhaseOutcome<P::StateSnapshot>, crate::lns::LnsRunError> {
    let PhaseFinalization {
        inputs,
        root_snapshot,
        root_score,
        root_fingerprint,
        base_scratch,
        accepted_prefixes,
        mut probes,
    } = phase;
    let Some(selected) = select_winner(accepted_prefixes) else {
        let restore_result = restore_root(
            problem,
            root_snapshot,
            &root_score,
            Some(&root_fingerprint),
            base_scratch.objective_current.as_ref(),
            base_scratch.objective_best.as_ref(),
            inputs.request.kind,
            inputs.phase_instance_ordinal,
            None,
            inputs.iteration,
            observer,
            objective_authority,
        );
        let decision = if probes
            .iter()
            .any(|probe| probe.outcome == LnsExplorationProbeOutcome::Accepted)
        {
            LnsExplorationPhaseDecision::NoRestorableAcceptedProbe
        } else {
            LnsExplorationPhaseDecision::NoAcceptedProbe
        };
        return uncommitted_after_restore(
            restore_result,
            inputs,
            root_fingerprint,
            root_score,
            probes,
            decision,
        );
    };
    let selected_probe_index = selected.probe_index;
    match install_selected_trajectory(
        problem,
        selected.snapshot.state.clone(),
        root_snapshot,
        &root_score,
        Some(&root_fingerprint),
        &selected.steps,
        &selected.scratch.current_score,
        selected.fingerprint.as_ref(),
        selected.scratch.objective_current.as_ref(),
        selected.scratch.objective_best.as_ref(),
        base_scratch.objective_current.as_ref(),
        base_scratch.objective_best.as_ref(),
        inputs.phase_instance_ordinal,
        checked_ordinal(selected.probe_index)?,
        observer,
        objective_authority,
    ) {
        Ok(()) => {}
        Err(TrajectoryInstallError::Objective(error)) => return Err(error.into()),
        Err(TrajectoryInstallError::State) => {
            return Ok(restore_failed_report(
                inputs,
                Some(root_fingerprint),
                root_score,
                probes,
            ));
        }
    }
    if let Some(probe) = probes.get_mut(selected_probe_index) {
        probe.committed = true;
        probe.outcome = LnsExplorationProbeOutcome::Committed;
    }
    let commit = ExplorationPhaseCommit {
        current_score: selected.scratch.current_score.clone(),
        best_score: selected.scratch.best_score.clone(),
        best_snapshot: selected.scratch.best_snapshot.clone(),
        best_origin: selected.scratch.best_origin.clone(),
        selected_occurrence: selected.snapshot.occurrence.clone(),
        acceptance: selected.scratch.acceptance.clone(),
        memory: selected.scratch.memory.clone(),
        accepted_count_delta: selected.scratch.accepted_count_delta,
        rejected_count_delta: selected.scratch.rejected_count_delta,
        report: selected.final_report.clone(),
        feedback_outcome: selected.feedback_outcome.clone(),
        stop_reason: selected.stop_reason,
    };
    Ok(ExplorationPhaseOutcome {
        report: phase_report(
            inputs,
            Some(root_fingerprint),
            root_score,
            probes,
            Some(selected_probe_index),
            LnsExplorationPhaseDecision::CommittedProbe,
        ),
        commit: Some(commit),
    })
}

fn checked_ordinal(value: usize) -> Result<u64, crate::lns::LnsRunError> {
    u64::try_from(value).map_err(|_error| crate::lns::LnsRunError::IdentityIntegerOverflow)
}
