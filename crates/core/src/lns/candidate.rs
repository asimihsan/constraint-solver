// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! LNS repair candidate evaluation.

#[path = "candidate/apply.rs"]
mod apply;
#[path = "candidate/batch.rs"]
mod batch;
#[path = "candidate/evaluation.rs"]
mod evaluation;
#[path = "candidate/evidence.rs"]
mod evidence;
#[path = "candidate/input.rs"]
mod input;
#[path = "candidate/lifecycle.rs"]
mod lifecycle;
#[path = "candidate/origin.rs"]
mod origin;
#[path = "candidate/predecision.rs"]
mod predecision;
#[path = "candidate/refinement.rs"]
mod refinement;
#[path = "candidate/scores.rs"]
mod scores;
#[path = "candidate/summary.rs"]
mod summary;
#[path = "candidate/support.rs"]
mod support;
#[path = "candidate/trial.rs"]
mod trial;

use crate::{
    EvaluatedScore, LnsLifecycleObserver, MultiLevelAcceptancePolicyState,
    MultiLevelAcceptanceReport, MultiLevelAcceptanceThresholds, StateFingerprint,
    policy::AcceptanceOutcome,
    repair::{RepairCandidates, RepairPoolReport},
};

use apply::evaluate_candidate;
pub(in crate::lns) use batch::handle_repair_batch;
pub use evaluation::{
    MeasuredRepairCandidateEvaluation, MeasuredRepairCandidateEvidence,
    MeasuredRepairCandidateOutcome, RepairCandidateEvaluation, RepairCandidateEvaluationOutcome,
    RepairCandidateObjectiveEvidence,
};
use evidence::commit_selected_candidate;
pub(in crate::lns) use input::RepairBatchInput;
use lifecycle::identity as lifecycle_identity;
pub(in crate::lns) use scores::CandidateScores;
use summary::report_parts;
use trial::{TrialEvaluation, compare_candidate_rank, compare_rejected_candidate_rank};

use super::{
    LnsBuiltRepairStatus, NeighborhoodOutcomeKind,
    memory::LnsMemoryState,
    objective_evidence::ObjectiveRuntimeAuthority,
    orchestrator::LnsProblem,
    outcome::{
        BuiltIterationContext, CommittedRepair, IterationContext, IterationOutcome,
        failed_built_repair_outcome, repaired_outcome,
    },
};

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "candidate evaluation keeps mutable score and objective authorities explicit"
)]
fn handle_repaired_candidates<P>(
    problem: &mut P,
    context: BuiltIterationContext,
    candidates: RepairCandidates,
    subproblem: &crate::RepairSubproblem,
    pool_report: Option<RepairPoolReport>,
    batch_evidence: Vec<crate::RepairEvidence>,
    mut scores: CandidateScores<'_>,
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
    let (prepared_candidates, refinement_origins) = if let Some(runtime) = refinement_runtime {
        let Some(refined) = refinement::refine_repair_candidates(
            problem, &context, subproblem, candidates, runtime, observer,
        )?
        else {
            predecision::record_empty_refined_pool(
                problem,
                pool_report.as_ref(),
                predecision_runtime,
                observer,
            )?;
            return Ok(failed_built_repair_outcome(
                context,
                LnsBuiltRepairStatus::Unsupported {
                    reason: "proposal refinement consumed every candidate".to_owned(),
                },
                NeighborhoodOutcomeKind::Unsupported,
                None,
                scores.best,
                batch_evidence,
            ));
        };
        (refined.candidates, refined.origins)
    } else {
        (candidates, std::collections::BTreeMap::new())
    };
    predecision::record_final_pool(
        problem,
        &prepared_candidates,
        pool_report.as_ref(),
        predecision_runtime,
        observer,
    )?;
    let trial_fingerprints = support::prepare_trial_fingerprints(
        problem,
        &prepared_candidates,
        scores.memory,
        context.execution,
        objective_authority.is_enabled(),
    );
    let mut trials = Vec::with_capacity(prepared_candidates.len());
    let evaluation_context = CandidateEvaluationContext {
        iteration: &context,
        current_score: &*scores.current,
        best_score: &*scores.best,
        acceptance: scores.acceptance,
        acceptance_thresholds: scores.acceptance_thresholds,
        memory: scores.memory,
    };
    for (proposal_ordinal, candidate) in prepared_candidates.into_iter().enumerate() {
        let Ok(proposal_origin) = origin::proposal_origin(
            &context,
            proposal_ordinal,
            &candidate,
            refinement_origins.get(&candidate.id),
        ) else {
            return Ok(failed_built_repair_outcome(
                context,
                LnsBuiltRepairStatus::Unsupported {
                    reason: "proposal ordinal exceeds canonical u64 identity".to_owned(),
                },
                NeighborhoodOutcomeKind::Unsupported,
                Some(crate::StopReason::BackendUnavailable),
                scores.best,
                batch_evidence,
            ));
        };
        trials.push(evaluate_candidate(
            problem,
            candidate,
            proposal_origin,
            &trial_fingerprints,
            &evaluation_context,
            observer,
            objective_authority,
        )?);
    }

    let rejected_count = trials
        .iter()
        .filter(|trial| trial.rejected())
        .fold(0_u64, |count, _trial| count.saturating_add(1));
    *scores.rejected_count = scores.rejected_count.saturating_add(rejected_count);

    if let Some(selected_index) = selected_trial_index(&trials) {
        trials[selected_index].mark_selected();
        let evaluations = finalize_proposal_decisions(&context, scores.best, &trials, observer);
        let selected = &trials[selected_index];
        let best_before_selection = scores.best.clone();
        let feedback_outcome = selected
            .facts()
            .and_then(|facts| facts.acceptance.as_ref())
            .map_or(NeighborhoodOutcomeKind::Rejected, |acceptance| {
                feedback_for_selected(acceptance, &best_before_selection)
            });
        commit_selected_candidate(
            problem,
            selected,
            &context,
            &mut scores,
            observer,
            objective_authority,
        )?;
        let best_improved = scores.best.score.values() < best_before_selection.score.values();
        observer.on_selected_application_committed(
            &evaluations[selected_index],
            &context.pre_repair_score,
            scores.current,
            best_improved,
        );
        return Ok(repaired_outcome(
            report_parts(
                context,
                selected,
                evaluations,
                pool_report,
                batch_evidence,
                scores.best.clone(),
            ),
            Some(CommittedRepair::new(
                selected.proposal_origin(),
                best_improved,
            )),
            feedback_outcome,
            None,
        ));
    }

    Ok(support::finish_rejected_candidates(
        context,
        trials,
        pool_report,
        batch_evidence,
        scores.best.clone(),
        observer,
    ))
}

struct CandidateEvaluationContext<'context> {
    iteration: &'context IterationContext,
    current_score: &'context EvaluatedScore,
    best_score: &'context EvaluatedScore,
    acceptance: &'context MultiLevelAcceptancePolicyState,
    acceptance_thresholds: Option<&'context MultiLevelAcceptanceThresholds>,
    memory: &'context LnsMemoryState,
}

fn finalize_proposal_decisions(
    context: &IterationContext,
    best_score: &EvaluatedScore,
    trials: &[TrialEvaluation],
    observer: &mut dyn LnsLifecycleObserver,
) -> Vec<RepairCandidateEvaluation> {
    let evaluations = trials
        .iter()
        .map(TrialEvaluation::project_legacy)
        .collect::<Vec<_>>();
    observer.on_proposal_decisions_finalized(&context.pre_repair_score, best_score, &evaluations);
    evaluations
}

fn memory_pre_fingerprint(
    memory: &LnsMemoryState,
    pre_fingerprint: Option<&StateFingerprint>,
) -> Option<StateFingerprint> {
    if memory.detects_repeats() {
        pre_fingerprint.cloned()
    } else {
        None
    }
}

fn memory_post_fingerprint(
    memory: &LnsMemoryState,
    post_fingerprint: Option<&StateFingerprint>,
) -> Option<StateFingerprint> {
    if memory.detects_repeats() {
        post_fingerprint.cloned()
    } else {
        None
    }
}

fn selected_trial_index(trials: &[TrialEvaluation]) -> Option<usize> {
    trials
        .iter()
        .enumerate()
        .filter(|(_index, trial)| trial.viable())
        .min_by(|(_left_index, left), (_right_index, right)| compare_candidate_rank(left, right))
        .map(|(index, _trial)| index)
}

fn feedback_for_selected(
    acceptance_report: &MultiLevelAcceptanceReport,
    best_before_selection: &EvaluatedScore,
) -> NeighborhoodOutcomeKind {
    if acceptance_report.candidate.score.values() < best_before_selection.score.values() {
        return NeighborhoodOutcomeKind::NewBest;
    }
    match acceptance_report.outcome {
        AcceptanceOutcome::AcceptedImprovement => NeighborhoodOutcomeKind::AcceptedImprovement,
        AcceptanceOutcome::AcceptedNonImprovement => {
            NeighborhoodOutcomeKind::AcceptedNonImprovement
        }
        AcceptanceOutcome::Rejected => NeighborhoodOutcomeKind::Rejected,
    }
}

fn representative_rejected_index(trials: &[TrialEvaluation]) -> usize {
    trials
        .iter()
        .enumerate()
        .min_by(|(_left_index, left), (_right_index, right)| {
            compare_rejected_candidate_rank(left, right)
        })
        .map_or(0, |(index, _trial)| index)
}

fn rejected_feedback_outcome(trial: &TrialEvaluation) -> NeighborhoodOutcomeKind {
    if trial.outcome() == RepairCandidateEvaluationOutcome::RejectedByMemory {
        return NeighborhoodOutcomeKind::RejectedByMemory;
    }
    NeighborhoodOutcomeKind::Rejected
}
