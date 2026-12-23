// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Reversible candidate application, authoritative measurement, and refusal recovery.

use super::{
    CandidateEvaluationContext, MeasuredRepairCandidateEvidence, MeasuredRepairCandidateOutcome,
    RepairCandidateObjectiveEvidence, TrialEvaluation, lifecycle_identity, memory_post_fingerprint,
    memory_pre_fingerprint, support,
};
use crate::lns::{
    LnsProblem, ScoreDelta,
    memory::{MemoryCandidate, memory_rejects, memory_report_for_candidate},
    objective_evidence::{
        AppliedObjectiveTrial, CapturedObjectiveTrial, ObjectiveRuntimeAuthority, TrialApplication,
    },
};
use crate::repair::{RepairCandidate, RepairFingerprintStatus};
use crate::{LnsLifecycleEvent, LnsLifecycleObserver};

pub(super) struct RuntimeMeasuredTrial {
    facts: MeasuredRepairCandidateEvidence,
    objective_evidence: Option<RepairCandidateObjectiveEvidence>,
}

impl RuntimeMeasuredTrial {
    pub(super) const fn facts(&self) -> &MeasuredRepairCandidateEvidence {
        &self.facts
    }

    pub(super) const fn objective_evidence(&self) -> Option<&RepairCandidateObjectiveEvidence> {
        self.objective_evidence.as_ref()
    }

    pub(super) fn mark_selected(&mut self) {
        self.facts.selected = true;
    }
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "trial apply, atomic capture, rollback, memory, and acceptance ordering stays linear and explicit"
)]
pub(super) fn evaluate_candidate<P>(
    problem: &mut P,
    candidate: RepairCandidate,
    proposal_origin: crate::LnsProposalOriginToken,
    trial_fingerprints: &support::TrialFingerprintCapture,
    context: &CandidateEvaluationContext<'_>,
    observer: &mut dyn LnsLifecycleObserver,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<TrialEvaluation, crate::LnsRunError>
where
    P: LnsProblem,
{
    let pre_fingerprint = trial_fingerprints.report();
    let fingerprint_status = candidate.fingerprint_status(pre_fingerprint);
    if let RepairFingerprintStatus::Stale {
        candidate: stale_candidate,
        current: stale_current,
    } = fingerprint_status
    {
        return Ok(TrialEvaluation::stale(
            context.iteration.neighborhood.clone(),
            candidate,
            proposal_origin,
            pre_fingerprint.cloned(),
            stale_candidate,
            stale_current,
        ));
    }

    let tabu_keys = if context.memory.filters_tabu() {
        problem.repair_tabu_keys(&context.iteration.neighborhood, &candidate.assignment)
    } else {
        Vec::new()
    };
    let applied = AppliedObjectiveTrial::apply(
        problem,
        objective_authority,
        TrialApplication::Lns {
            assignment: &candidate.assignment,
            origin: &proposal_origin,
        },
        context.current_score,
        trial_fingerprints.rollback().cloned(),
    );
    let measured_trial = match applied.capture() {
        CapturedObjectiveTrial::Measured(trial) => trial,
        CapturedObjectiveTrial::Refused(trial) => {
            let verified = trial.rollback_and_verify(|| {
                observer.on_trial_rollback_observed(&proposal_origin);
            })?;
            return Ok(TrialEvaluation::refused(
                context.iteration.neighborhood.clone(),
                candidate,
                proposal_origin,
                fingerprint_status,
                pre_fingerprint.cloned(),
                verified,
            ));
        }
        CapturedObjectiveTrial::Failed(trial) => {
            return Err(trial.rollback(|| {
                observer.on_trial_rollback_observed(&proposal_origin);
            }));
        }
    };
    let measured_score = &measured_trial.state().score;
    let selected_action = context
        .iteration
        .neighborhood
        .operator_selection
        .as_ref()
        .map(crate::lns::OperatorSelectionEvidence::selected_action);
    let pending_objective_evidence = measured_trial
        .objective()
        .proposal_evidence(measured_trial.state().snapshot.as_ref(), selected_action);
    let lifecycle_enabled = observer.wants_lifecycle_events();
    let post_apply_fingerprints = support::post_apply_fingerprints(
        measured_trial.problem(),
        context.iteration.execution,
        pre_fingerprint.is_some(),
        lifecycle_enabled,
    );
    let post_fingerprint = post_apply_fingerprints.report;
    let lifecycle_post_fingerprint = post_apply_fingerprints.lifecycle;
    let pending_score_delta =
        ScoreDelta::between(&context.iteration.pre_repair_score, measured_score);
    let memory_report = memory_report_for_candidate(
        context.memory,
        MemoryCandidate {
            pre_fingerprint: memory_pre_fingerprint(context.memory, pre_fingerprint),
            post_fingerprint: memory_post_fingerprint(context.memory, post_fingerprint.as_ref()),
            tabu_keys,
            iteration: context.iteration.iteration,
            current_score: context.current_score,
            candidate_score: measured_score,
            best_score: context.best_score,
        },
    );
    let memory_rejected = memory_rejects(memory_report.as_ref());
    let captured = measured_trial.rollback(|| {
        observer.on_trial_rollback_observed(&proposal_origin);
    });
    let post_apply_score = captured.score;
    let objective_evidence = pending_objective_evidence?;
    if lifecycle_enabled {
        let restored_score = objective_authority.lifecycle_current_score(problem);
        let restored_fingerprint = problem.state_fingerprint();
        observer.on_lifecycle_event(&LnsLifecycleEvent::TrialRolledBack(lifecycle_identity(
            context.iteration,
            &candidate,
            lifecycle_post_fingerprint,
            restored_fingerprint,
            post_apply_score.clone(),
            restored_score,
        )));
    }

    let (score_delta, score_delta_error) = match pending_score_delta {
        Ok(delta) => (Some(delta), None),
        Err(error) => (None, Some(error)),
    };
    let acceptance = (!memory_rejected).then(|| {
        context.acceptance.decide_with_thresholds(
            context.current_score,
            &post_apply_score,
            context.best_score,
            context.acceptance_thresholds,
        )
    });
    let outcome = match acceptance.as_ref() {
        None => MeasuredRepairCandidateOutcome::RejectedByMemory,
        Some(report) if report.accepted() => MeasuredRepairCandidateOutcome::Viable,
        Some(_) => MeasuredRepairCandidateOutcome::RejectedByAcceptance,
    };
    let measurement = RuntimeMeasuredTrial {
        facts: MeasuredRepairCandidateEvidence {
            post_fingerprint,
            post_apply_score,
            score_delta,
            score_delta_error,
            memory: memory_report,
            acceptance,
            outcome,
            selected: false,
        },
        objective_evidence,
    };
    Ok(TrialEvaluation::measured(
        context.iteration.neighborhood.clone(),
        candidate,
        proposal_origin,
        fingerprint_status,
        pre_fingerprint.cloned(),
        measurement,
    ))
}
