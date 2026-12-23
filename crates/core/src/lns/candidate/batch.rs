// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Repair-batch dispatch and operator-visit finalization.

use crate::{
    LnsLifecycleObserver, OperatorVisitFailureCode, OperatorVisitOutcome,
    OperatorVisitUnsupportedCode, RepairEvidence, repair::RepairBatchStatus,
};

use super::{CandidateScores, RepairBatchInput, handle_repaired_candidates};
use crate::lns::{
    LnsBuiltRepairStatus, NeighborhoodOutcomeKind,
    objective_evidence::ObjectiveRuntimeAuthority,
    orchestrator::LnsProblem,
    outcome::{
        BuiltIterationContext, IterationContext, IterationOutcome, failed_built_repair_outcome,
    },
};

#[expect(
    clippy::too_many_arguments,
    reason = "repair dispatch keeps problem, evidence, mutable score state, observer, and score authority explicit"
)]
pub(in crate::lns) fn handle_repair_batch<P>(
    problem: &mut P,
    mut context: BuiltIterationContext,
    input: RepairBatchInput,
    subproblem: &crate::RepairSubproblem,
    mut subproblem_evidence: Vec<RepairEvidence>,
    scores: CandidateScores<'_>,
    observer: &mut dyn LnsLifecycleObserver,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
    refinement_runtime: Option<
        &mut crate::lns::operator_lifecycle::ProposalRefinementRuntime<'_, P>,
    >,
    predecision_runtime: Option<&mut crate::lns::PredecisionOnlineRuntime<'_, P>>,
) -> Result<IterationOutcome, crate::LnsRunError>
where
    P: LnsProblem,
{
    let (mut batch, requested_pool) = input.into_parts();
    let batch_evidence = batch.take_evidence();
    if let Err(error) = batch.validate_requested_candidate_limit(requested_pool) {
        subproblem_evidence.extend(batch_evidence);
        let repair_status = LnsBuiltRepairStatus::InvalidBatch { error };
        let observed_status = context.status(repair_status.clone());
        start_step(
            &context,
            crate::LnsStepDecisionOutcome::NoProposal(observed_status),
            observer,
        );
        finalize_operator_visit(
            &mut context,
            OperatorVisitOutcome::Failed {
                code: OperatorVisitFailureCode::BoundExceeded,
            },
            observer,
        );
        return Ok(failed_built_repair_outcome(
            context,
            repair_status,
            NeighborhoodOutcomeKind::Unsupported,
            Some(crate::StopReason::BackendUnavailable),
            scores.best,
            subproblem_evidence,
        ));
    }
    let status = batch.status();
    if status != RepairBatchStatus::Repaired {
        subproblem_evidence.extend(batch_evidence.iter().cloned());
        let repair_status = status_evidence(&batch, &status);
        start_step(
            &context,
            crate::LnsStepDecisionOutcome::NoProposal(context.status(repair_status)),
            observer,
        );
        finalize_operator_visit(&mut context, outcome_for_status(&status), observer);
    }
    match status {
        RepairBatchStatus::Repaired => handle_repaired_batch(
            problem,
            context,
            batch,
            subproblem,
            subproblem_evidence,
            batch_evidence,
            scores,
            observer,
            objective_authority,
            refinement_runtime,
            predecision_runtime,
        ),
        RepairBatchStatus::Infeasible => Ok(failed_built_repair_outcome(
            context,
            LnsBuiltRepairStatus::Infeasible {
                core: batch.infeasible_core().unwrap_or_default().to_vec(),
            },
            NeighborhoodOutcomeKind::Infeasible,
            None,
            scores.best,
            subproblem_evidence,
        )),
        // An unsupported subproblem disqualifies THIS operator visit, not the
        // backend: the run continues so the rest of the operator portfolio
        // keeps its remaining budget (forward-check illegal moves out of the
        // move set — Cazenave et al. 2025 — rather than aborting the search).
        // `BackendUnavailable` is reserved for contract breaches where no
        // further repair can be trusted (invalid batch, malformed output).
        // Measured consequence of the old mapping: one operator whose
        // objective overflowed the backend's i32 encoding terminated every
        // run at attempt 2 of 8, which presented as "search too weak".
        RepairBatchStatus::Unsupported => Ok(failed_built_repair_outcome(
            context,
            LnsBuiltRepairStatus::Unsupported {
                reason: batch.unsupported_reason().unwrap_or_default().to_owned(),
            },
            NeighborhoodOutcomeKind::Unsupported,
            None,
            scores.best,
            subproblem_evidence,
        )),
        RepairBatchStatus::Timeout => Ok(failed_built_repair_outcome(
            context,
            LnsBuiltRepairStatus::Timeout,
            NeighborhoodOutcomeKind::Timeout,
            None,
            scores.best,
            subproblem_evidence,
        )),
        RepairBatchStatus::Invalid { error } => Ok(failed_built_repair_outcome(
            context,
            LnsBuiltRepairStatus::InvalidBatch { error },
            NeighborhoodOutcomeKind::Unsupported,
            Some(crate::StopReason::BackendUnavailable),
            scores.best,
            subproblem_evidence,
        )),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "repaired-batch dispatch preserves explicit evidence and score authorities"
)]
fn handle_repaired_batch<P: LnsProblem>(
    problem: &mut P,
    mut context: BuiltIterationContext,
    batch: crate::RepairBatch,
    subproblem: &crate::RepairSubproblem,
    mut subproblem_evidence: Vec<RepairEvidence>,
    batch_evidence: Vec<RepairEvidence>,
    scores: CandidateScores<'_>,
    observer: &mut dyn LnsLifecycleObserver,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
    refinement_runtime: Option<
        &mut crate::lns::operator_lifecycle::ProposalRefinementRuntime<'_, P>,
    >,
    predecision_runtime: Option<&mut crate::lns::PredecisionOnlineRuntime<'_, P>>,
) -> Result<IterationOutcome, crate::LnsRunError> {
    let pool_report = batch.pool_report().cloned();
    let Some(candidates) = batch.into_candidates() else {
        subproblem_evidence.extend(batch_evidence);
        let repair_status = LnsBuiltRepairStatus::Unsupported {
            reason: "repaired repair batch had no candidates".to_owned(),
        };
        start_step(
            &context,
            crate::LnsStepDecisionOutcome::NoProposal(context.status(repair_status.clone())),
            observer,
        );
        finalize_operator_visit(
            &mut context,
            OperatorVisitOutcome::Failed {
                code: OperatorVisitFailureCode::MalformedOutput,
            },
            observer,
        );
        return Ok(failed_built_repair_outcome(
            context,
            repair_status,
            NeighborhoodOutcomeKind::Unsupported,
            Some(crate::StopReason::BackendUnavailable),
            scores.best,
            subproblem_evidence,
        ));
    };
    start_step(
        &context,
        crate::LnsStepDecisionOutcome::ProposalsEvaluated,
        observer,
    );
    finalize_operator_visit(
        &mut context,
        OperatorVisitOutcome::CandidatesRealized {
            proposal_count: u64::try_from(candidates.len()).unwrap_or(u64::MAX),
        },
        observer,
    );
    handle_repaired_candidates(
        problem,
        context,
        candidates,
        subproblem,
        pool_report,
        batch_evidence,
        scores,
        observer,
        objective_authority,
        refinement_runtime,
        predecision_runtime,
    )
}

fn start_step(
    context: &IterationContext,
    outcome: crate::LnsStepDecisionOutcome,
    observer: &mut dyn LnsLifecycleObserver,
) {
    observer.on_repaired_step_started(
        context.iteration,
        context.execution,
        context.phase_instance_ordinal,
        context.trajectory_ordinal,
        context.step_decision_ordinal,
        &context.neighborhood,
        context
            .pending_operator_visit
            .as_ref()
            .map(|visit| &visit.action),
        outcome,
    );
}

fn status_evidence(batch: &crate::RepairBatch, status: &RepairBatchStatus) -> LnsBuiltRepairStatus {
    debug_assert_ne!(
        status,
        &RepairBatchStatus::Repaired,
        "repaired batches are handled before status evidence is requested"
    );
    match status {
        RepairBatchStatus::Infeasible => LnsBuiltRepairStatus::Infeasible {
            core: batch.infeasible_core().unwrap_or_default().to_vec(),
        },
        RepairBatchStatus::Unsupported => LnsBuiltRepairStatus::Unsupported {
            reason: batch.unsupported_reason().unwrap_or_default().to_owned(),
        },
        RepairBatchStatus::Invalid { error } => LnsBuiltRepairStatus::InvalidBatch {
            error: error.clone(),
        },
        RepairBatchStatus::Repaired | RepairBatchStatus::Timeout => LnsBuiltRepairStatus::Timeout,
    }
}

const fn outcome_for_status(status: &RepairBatchStatus) -> OperatorVisitOutcome {
    match status {
        RepairBatchStatus::Repaired => OperatorVisitOutcome::EligibleNoProposal {
            reason: crate::OperatorVisitNoProposalReason::EmptyBatch,
        },
        RepairBatchStatus::Infeasible => OperatorVisitOutcome::EligibleNoProposal {
            reason: crate::OperatorVisitNoProposalReason::Infeasible,
        },
        RepairBatchStatus::Unsupported => OperatorVisitOutcome::Unsupported {
            code: OperatorVisitUnsupportedCode::Scope,
        },
        RepairBatchStatus::Timeout => OperatorVisitOutcome::Failed {
            code: OperatorVisitFailureCode::BackendTimeout,
        },
        RepairBatchStatus::Invalid { .. } => OperatorVisitOutcome::Failed {
            code: OperatorVisitFailureCode::MalformedOutput,
        },
    }
}

fn finalize_operator_visit(
    context: &mut IterationContext,
    outcome: OperatorVisitOutcome,
    observer: &mut dyn LnsLifecycleObserver,
) {
    context.producing_operator_visit = observer.on_neighborhood_operator_visit_finalized(
        context.iteration,
        context.execution,
        context.phase_instance_ordinal,
        context.trajectory_ordinal,
        context.step_decision_ordinal,
        context.pending_operator_visit.as_ref(),
        outcome,
    );
}
