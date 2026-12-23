// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Selected-candidate lifecycle evidence around the model mutation boundary.

use super::{CandidateScores, IterationContext, LnsProblem, TrialEvaluation, lifecycle_identity};
use crate::lns::{SelectedCommitCaptureError, objective_evidence::ObjectiveRuntimeAuthority};
use crate::{LnsLifecycleEvent, LnsLifecycleObserver};

pub(super) fn commit_selected_candidate<P>(
    problem: &mut P,
    selected: &TrialEvaluation,
    context: &IterationContext,
    scores: &mut CandidateScores<'_>,
    observer: &mut dyn LnsLifecycleObserver,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<(), crate::LnsRunError>
where
    P: LnsProblem,
{
    let authority = match context.execution {
        crate::LnsDecisionExecutionContext::Ordinary => crate::SearchStateAuthority::LiveCurrent,
        crate::LnsDecisionExecutionContext::Exploration(_) => {
            crate::SearchStateAuthority::TrajectoryLocal
        }
    };
    let reserved_visit =
        observer.reserve_selected_search_visit(selected.proposal_origin(), authority);
    let lifecycle_enabled = observer.wants_lifecycle_events();
    let pre_score = lifecycle_enabled.then(|| objective_authority.lifecycle_current_score(problem));
    let pre_fingerprint = lifecycle_enabled
        .then(|| problem.state_fingerprint())
        .flatten();
    let undo = problem.apply_repair_assignment(crate::ProposalApplicationContext {
        assignment: &selected.candidate().assignment,
        origin: crate::ProposalApplicationOrigin::Lns(selected.proposal_origin()),
        role: crate::ProposalApplicationRole::LnsSelected,
    });
    let Some(facts) = selected.facts() else {
        problem.undo_repair_assignment(undo);
        return Err(SelectedCommitCaptureError::ScoreMismatch.into());
    };
    let committed = match objective_authority.capture_selected(
        problem,
        &facts.post_apply_score,
        selected.expected_snapshot(),
        lifecycle_enabled,
    ) {
        Ok(committed) => committed,
        Err(error) => {
            problem.undo_repair_assignment(undo);
            return Err(error.into());
        }
    };
    let post_score = lifecycle_enabled.then(|| committed.score.clone());
    let post_fingerprint = lifecycle_enabled
        .then(|| problem.state_fingerprint())
        .flatten();
    let best_improved = committed.score.score.values() < scores.best.score.values();
    objective_authority.install_selected(&committed, best_improved);
    if let Some(acceptance) = facts.acceptance.as_ref() {
        let _observation = scores.acceptance.observe(acceptance);
    }
    *scores.current = committed.score;
    if best_improved {
        scores.best.clone_from(scores.current);
    }
    scores.memory.remember_accepted(
        facts.post_fingerprint.clone(),
        selected.tabu_keys(),
        context.iteration,
    );
    *scores.accepted_count = scores.accepted_count.saturating_add(1);
    if let Some(visit) = reserved_visit.as_ref() {
        observer.commit_selected_search_visit(visit);
    }
    if let (Some(lifecycle_pre_score), Some(lifecycle_post_score)) = (pre_score, post_score) {
        observer.on_lifecycle_event(&LnsLifecycleEvent::AcceptedCommitted(lifecycle_identity(
            context,
            selected.candidate(),
            pre_fingerprint,
            post_fingerprint,
            lifecycle_pre_score,
            lifecycle_post_score,
        )));
    }
    Ok(())
}
