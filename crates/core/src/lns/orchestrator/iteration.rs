// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! One bounded repair invocation and its pre-backend exits.

use crate::{
    LnsLifecycleObserver, OperatorVisitFailureCode, OperatorVisitOutcome,
    OperatorVisitUnsupportedCode, repair::RepairBatchBackend,
};

use crate::lns::{
    LnsBuiltRepairStatus, LnsRepairStatus, NeighborhoodOutcomeKind,
    candidate::{CandidateScores, RepairBatchInput, handle_repair_batch},
    objective_evidence::ObjectiveRuntimeAuthority,
    orchestrator::LnsProblem,
    outcome::{
        BuiltIterationContext, IterationContext, IterationOutcome, build_failed_outcome,
        oversized_repair_pool_outcome,
    },
};

#[expect(
    clippy::too_many_arguments,
    reason = "repair, score, objective, observation, and refinement authorities remain explicit"
)]
pub(in crate::lns) fn run_iteration<P, B>(
    problem: &mut P,
    backend: &B,
    mut iteration_context: IterationContext,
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
    B: RepairBatchBackend,
{
    match problem.build_repair_subproblem(&iteration_context.neighborhood) {
        Ok(subproblem) => {
            let mut context = BuiltIterationContext::new(iteration_context, &subproblem);
            let evidence = subproblem.evidence.clone();
            let requested_pool = subproblem.repair_pool;
            if let Some(finalized_maximum) = context.finalized_repair_pool_maximum
                && requested_pool.max_candidate_count() > finalized_maximum.max_candidate_count()
            {
                let repair_status = LnsBuiltRepairStatus::InvalidBatch {
                    error:
                        crate::RepairBatchValidationError::RequestedPoolExceedsFinalizedMaximum {
                            requested: u64::try_from(requested_pool.max_candidate_count())
                                .unwrap_or(u64::MAX),
                            finalized_maximum: u64::try_from(
                                finalized_maximum.max_candidate_count(),
                            )
                            .unwrap_or(u64::MAX),
                        },
                };
                let observed_status = context.status(repair_status);
                finalize_no_proposal_visit(&mut context, observed_status, observer);
                return Ok(oversized_repair_pool_outcome(
                    context,
                    scores.best,
                    evidence,
                    requested_pool,
                    finalized_maximum,
                ));
            }
            if let Some(runtime) = predecision_runtime.as_deref() {
                runtime.repair_domain(problem, &context.neighborhood, &subproblem, observer)?;
            }
            handle_repair_batch(
                problem,
                context,
                RepairBatchInput::new(backend.repair_batch(&subproblem), requested_pool),
                &subproblem,
                evidence,
                scores,
                observer,
                objective_authority,
                refinement_runtime,
                predecision_runtime,
            )
        }
        Err(failure) => {
            let repair_status = LnsRepairStatus::BuildFailed {
                failure: failure.clone().into_evidence(),
            };
            finalize_no_proposal_visit(&mut iteration_context, repair_status, observer);
            Ok(build_failed_outcome(
                iteration_context,
                failure,
                NeighborhoodOutcomeKind::BuildFailed,
                None,
                scores.best,
                Vec::new(),
            ))
        }
    }
}

fn finalize_no_proposal_visit(
    context: &mut IterationContext,
    repair_status: LnsRepairStatus,
    observer: &mut dyn LnsLifecycleObserver,
) {
    let Some(pending) = context.pending_operator_visit.as_ref() else {
        return;
    };
    let visit_outcome = outcome_for_repair_status(&repair_status);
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
        crate::LnsStepDecisionOutcome::NoProposal(repair_status),
    );
    context.producing_operator_visit = observer.on_neighborhood_operator_visit_finalized(
        context.iteration,
        context.execution,
        context.phase_instance_ordinal,
        context.trajectory_ordinal,
        context.step_decision_ordinal,
        Some(pending),
        visit_outcome,
    );
}

fn outcome_for_repair_status(status: &LnsRepairStatus) -> OperatorVisitOutcome {
    match status {
        LnsRepairStatus::BuildFailed { failure } => match failure.kind() {
            crate::LnsRepairBuildFailureKind::Unsupported => OperatorVisitOutcome::Unsupported {
                code: OperatorVisitUnsupportedCode::Scope,
            },
            crate::LnsRepairBuildFailureKind::DomainValidation => OperatorVisitOutcome::Failed {
                code: OperatorVisitFailureCode::DomainRejected,
            },
            crate::LnsRepairBuildFailureKind::InvalidNeighborhood
            | crate::LnsRepairBuildFailureKind::InvalidModel
            | crate::LnsRepairBuildFailureKind::InvalidReferenceAssignment => {
                OperatorVisitOutcome::Failed {
                    code: OperatorVisitFailureCode::MalformedOutput,
                }
            }
            crate::LnsRepairBuildFailureKind::Other => OperatorVisitOutcome::Failed {
                code: OperatorVisitFailureCode::InternalInvariant,
            },
        },
        LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::InvalidBatch { .. },
            ..
        } => OperatorVisitOutcome::Failed {
            code: OperatorVisitFailureCode::BoundExceeded,
        },
        LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::Unsupported { .. },
            ..
        } => OperatorVisitOutcome::Unsupported {
            code: OperatorVisitUnsupportedCode::Scope,
        },
        LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::Infeasible { .. },
            ..
        } => OperatorVisitOutcome::EligibleNoProposal {
            reason: crate::OperatorVisitNoProposalReason::Infeasible,
        },
        LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::Timeout,
            ..
        } => OperatorVisitOutcome::Failed {
            code: OperatorVisitFailureCode::BackendTimeout,
        },
        LnsRepairStatus::Built {
            outcome: LnsBuiltRepairStatus::Repaired,
            ..
        } => OperatorVisitOutcome::EligibleNoProposal {
            reason: crate::OperatorVisitNoProposalReason::EmptyBatch,
        },
    }
}
