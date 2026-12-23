// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Continuation-sweep sampling for exploratory trajectories.

use crate::{
    DeterministicRng, LnsLifecycleObserver, Reservoir, ShuffleRngExt as _, StateFingerprint,
};
use std::collections::BTreeSet;

use super::support::{
    ContinuationSamplingError, PendingArm, no_continuation_probe, normalize_candidates,
    restore_root, sequence_key_with_attempts, sorted_frontier,
};
use super::{
    PhaseInputs, PrefixState,
    selection::{ExplorationSweepContext, exploration_sweep},
};
use crate::lns::{
    LnsExplorationProbeReport,
    objective_evidence::{ObjectiveRuntimeAuthority, StoredObjectiveState},
    orchestrator::LnsProblem,
};

#[expect(
    clippy::too_many_arguments,
    reason = "sampling needs explicit problem, selector, root, frontier, telemetry, budget, and depth"
)]
pub(super) fn sample_continuations<P, S, StateSnapshot>(
    problem: &mut P,
    selector: &mut S,
    inputs: &PhaseInputs<'_>,
    root_snapshot: &StateSnapshot,
    root_fingerprint: &StateFingerprint,
    frontier: &[PrefixState<StateSnapshot>],
    probes: &mut Vec<LnsExplorationProbeReport>,
    probe_budget: u64,
    depth: usize,
    observer: &mut dyn LnsLifecycleObserver,
    evidence_enabled: bool,
    root_current: Option<&StoredObjectiveState>,
    root_best: Option<&StoredObjectiveState>,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<Vec<PendingArm<StateSnapshot>>, ContinuationSamplingError>
where
    P: LnsProblem<StateSnapshot = StateSnapshot>,
    S: crate::DecisionEvidenceBoundedSelector<P>,
    StateSnapshot: Clone,
{
    let reservoir_budget = usize::try_from(probe_budget)
        .map_err(|_error| ContinuationSamplingError::IdentityIntegerOverflow)?;
    let mut reservoir = Reservoir::new(reservoir_budget);
    let mut observed_visits = Vec::new();
    let mut rng = continuation_rng(inputs, selector.selector_id(), depth);
    for prefix in sorted_frontier(frontier) {
        restore_root(
            problem,
            prefix.snapshot.state.clone(),
            &prefix.scratch.current_score,
            prefix.fingerprint.as_ref(),
            prefix.scratch.objective_current.as_ref(),
            prefix.scratch.objective_best.as_ref(),
            inputs.request.kind,
            inputs.phase_instance_ordinal,
            Some(
                u64::try_from(prefix.probe_index)
                    .map_err(|_error| ContinuationSamplingError::IdentityIntegerOverflow)?,
            ),
            inputs.iteration,
            observer,
            objective_authority,
        )
        .map_err(ContinuationSamplingError::from_restore)?;
        let selection = exploration_sweep(
            selector,
            problem,
            &ExplorationSweepContext::new(
                inputs.iteration,
                inputs.seed,
                u64::from(inputs.request.operator_repeat_attempts),
                evidence_enabled,
                inputs.request.kind,
                inputs.phase_instance_ordinal,
            ),
            observer,
        )
        .map_err(ContinuationSamplingError::OperatorSelectionTranscript)?;
        let (raw_result, visits) = selection.into_parts();
        let Some(raw) = raw_result else {
            return Err(ContinuationSamplingError::UnsupportedSelector);
        };
        let continuations = normalize_candidates(raw, visits, selector.selector_id());
        if continuations.is_empty() {
            observer.on_preproposal_decision(
                inputs.iteration,
                crate::LnsDecisionExecutionContext::Exploration(inputs.request.kind),
                Some(inputs.phase_instance_ordinal),
                prefix.snapshot.occurrence.trajectory_ordinal,
                u64::try_from(prefix.sequence.len())
                    .map_err(|_error| ContinuationSamplingError::IdentityIntegerOverflow)?,
                crate::LnsStepDecisionOutcome::NoContinuation,
            );
            probes.push(no_continuation_probe(probes.len(), prefix));
            continue;
        }
        observed_visits.extend(
            continuations
                .iter()
                .filter_map(|next| next.producing_visit().cloned()),
        );
        for next in continuations {
            let mut sequence = prefix.sequence.clone();
            sequence.push(next.neighborhood().clone());
            let mut indices = prefix
                .steps
                .iter()
                .map(|step| step.attempt_index)
                .collect::<Vec<_>>();
            indices.push(next.attempt_index());
            reservoir.push(
                PendingArm::new(
                    prefix.clone(),
                    next,
                    sequence_key_with_attempts(&sequence, &indices),
                ),
                &mut rng,
            );
        }
    }
    let mut pending = reservoir.into_vec();
    report_exhausted_visits(inputs, &observed_visits, &pending, observer);
    restore_root(
        problem,
        root_snapshot.clone(),
        inputs.current_score,
        Some(root_fingerprint),
        root_current,
        root_best,
        inputs.request.kind,
        inputs.phase_instance_ordinal,
        None,
        inputs.iteration,
        observer,
        objective_authority,
    )
    .map_err(ContinuationSamplingError::from_restore)?;
    pending.sort_by(|left, right| left.sequence_key().cmp(right.sequence_key()));
    pending.shuffle_with_rng(&mut rng);
    Ok(pending)
}

fn continuation_rng(inputs: &PhaseInputs<'_>, selector_id: &str, depth: usize) -> DeterministicRng {
    DeterministicRng::with_stream(
        inputs.seed,
        format!(
            "lns-exploration:{selector_id}:iteration:{}:depth:{depth}",
            inputs.iteration
        ),
    )
}

fn report_exhausted_visits<StateSnapshot>(
    inputs: &PhaseInputs<'_>,
    observed_visits: &[crate::PendingNeighborhoodOperatorVisit],
    pending: &[PendingArm<StateSnapshot>],
    observer: &mut dyn LnsLifecycleObserver,
) {
    let retained = pending
        .iter()
        .filter_map(PendingArm::producing_visit)
        .map(|visit| visit.occurrence.clone())
        .collect::<BTreeSet<_>>();
    for visit in observed_visits
        .iter()
        .filter(|visit| !retained.contains(&visit.occurrence))
    {
        observer.on_neighborhood_operator_visit_work_exhausted(
            inputs.iteration,
            crate::LnsDecisionExecutionContext::Exploration(inputs.request.kind),
            Some(inputs.phase_instance_ordinal),
            visit.occurrence.selection_ordinal,
            visit,
            crate::OperatorVisitWorkExhaustedCode::SearchWork,
        );
    }
}
