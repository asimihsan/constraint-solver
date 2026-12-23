// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! One exploratory repair-step evaluation.

use crate::{LnsLifecycleObserver, Neighborhood, NeighborhoodSelector, repair::RepairBatchBackend};

use super::{PhaseInputs, PhaseScratch, StepEvaluation, types::SelectedStepSnapshot};
use crate::lns::{
    candidate::CandidateScores,
    objective_evidence::ObjectiveRuntimeAuthority,
    orchestrator::{LnsProblem, run_iteration},
    outcome::IterationContext,
};

#[expect(
    clippy::too_many_arguments,
    reason = "phase evaluation receives explicit problem, selector authority, backend, state, and observer"
)]
pub(super) fn evaluate_step<P, S, B>(
    problem: &mut P,
    selector: &S,
    backend: &B,
    inputs: &PhaseInputs<'_>,
    scratch: PhaseScratch<P::StateSnapshot>,
    neighborhood: &Neighborhood,
    trajectory_ordinal: u64,
    step_decision_ordinal: u64,
    observer: &mut dyn LnsLifecycleObserver,
    pending_operator_visit: Option<crate::PendingNeighborhoodOperatorVisit>,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
    refinement_runtime: Option<
        &mut crate::lns::operator_lifecycle::ProposalRefinementRuntime<'_, P>,
    >,
) -> Result<StepEvaluation<P::StateSnapshot>, crate::LnsRunError>
where
    P: LnsProblem,
    S: NeighborhoodSelector<P>,
    B: RepairBatchBackend,
{
    let finalized_repair_pool_maximum = selector.selected_repair_pool_bound(neighborhood);
    let mut current_score = scratch.current_score;
    let mut best_score = scratch.best_score;
    let previous_best_score = best_score.clone();
    let previous_best_snapshot = scratch.best_snapshot;
    let previous_best_origin = scratch.best_origin;
    let mut acceptance = scratch.acceptance;
    let mut memory = scratch.memory;
    let mut accepted_count = scratch.accepted_count_delta;
    let mut rejected_count = scratch.rejected_count_delta;
    let mut outcome = run_iteration(
        problem,
        backend,
        IterationContext::new(
            inputs.iteration,
            neighborhood.clone(),
            inputs.backend_name.to_owned(),
            current_score.clone(),
            inputs.backend_capabilities.clone(),
        )
        .with_pending_operator_visit(pending_operator_visit)
        .with_exploration_identity(
            crate::LnsDecisionExecutionContext::Exploration(inputs.request.kind),
            inputs.phase_instance_ordinal,
            trajectory_ordinal,
            step_decision_ordinal,
        )
        .with_finalized_repair_pool_maximum(finalized_repair_pool_maximum),
        CandidateScores {
            current: &mut current_score,
            best: &mut best_score,
            acceptance: &mut acceptance,
            memory: &mut memory,
            accepted_count: &mut accepted_count,
            rejected_count: &mut rejected_count,
            acceptance_thresholds: inputs.request.acceptance_thresholds.as_ref(),
        },
        observer,
        objective_authority,
        refinement_runtime,
        None,
    )?;
    outcome.explain_failure(problem);
    // `run_iteration` owns the exact step decision for both repaired and
    // no-proposal outcomes. Re-projecting a failed build here would duplicate
    // the same exploration trajectory/step identity.
    let committed = outcome.committed_occurrence();
    let snapshot = committed.and_then(|occurrence| {
        problem.snapshot_state().map(|state| SelectedStepSnapshot {
            state,
            occurrence: occurrence.clone(),
        })
    });
    let fingerprint = committed.and_then(|_| problem.state_fingerprint());
    let best_snapshot = if best_score.score.values() < previous_best_score.score.values() {
        snapshot.as_ref().map(|selected| {
            crate::lns::final_report::IdentifiedSnapshot::new(
                selected.state.clone(),
                fingerprint.clone(),
            )
        })
    } else {
        previous_best_snapshot
    };
    let best_origin = if best_score.score.values() < previous_best_score.score.values() {
        outcome.report().best_promotion_origin.clone()
    } else {
        previous_best_origin
    };
    Ok(StepEvaluation {
        scratch: PhaseScratch {
            current_score,
            best_score,
            best_snapshot,
            best_origin,
            acceptance,
            memory,
            accepted_count_delta: accepted_count,
            rejected_count_delta: rejected_count,
            objective_current: objective_authority.current_pair(),
            objective_best: objective_authority.best_pair(),
        },
        snapshot,
        fingerprint,
        feedback_outcome: outcome.feedback_outcome().clone(),
        stop_reason: outcome.stop_reason(),
        report: outcome.into_report(),
    })
}
