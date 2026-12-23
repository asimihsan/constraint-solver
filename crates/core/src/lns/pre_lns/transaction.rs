// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Atomic objective verification and selected pre-LNS commit.

use crate::{
    LnsProblem, PreLnsExecutionError, ProposalApplicationContext, ProposalApplicationOrigin,
    ProposalApplicationRole,
};

use super::execution::{PreLnsRuntime, TrialCandidate};

pub(super) fn commit_selected<P: LnsProblem>(
    problem: &mut P,
    runtime: &mut PreLnsRuntime<'_, P>,
    objective: &mut crate::lns::objective_evidence::ObjectiveRuntimeAuthority<'_, P>,
    selected: &TrialCandidate<P>,
    prior_score: &crate::EvaluatedScore,
) -> Result<(), PreLnsExecutionError> {
    let prior_fingerprint = problem.state_fingerprint();
    let prior_current = objective.current_pair();
    let prior_best = objective.best_pair();
    runtime.resources.observe("selected", 1)?;
    let undo = problem.apply_repair_assignment(ProposalApplicationContext {
        assignment: &selected.assignment,
        origin: ProposalApplicationOrigin::PreLns(&selected.origin),
        role: ProposalApplicationRole::PreLnsSelected,
    });
    let selected_capture = objective.capture_selected(
        problem,
        &selected.score,
        selected.objective_snapshot.as_ref(),
        true,
    );
    let post_fingerprint = problem.state_fingerprint();
    let committed = match selected_capture {
        Ok(committed)
            if committed.score == selected.score
                && (selected.state_fingerprint.is_none()
                    || post_fingerprint == selected.state_fingerprint) =>
        {
            committed
        }
        capture => {
            let primary = match capture {
                Err(source) => crate::PreLnsObjectivePrimaryError::SelectedCapture { source },
                Ok(committed) if committed.score != selected.score => {
                    crate::PreLnsObjectivePrimaryError::SelectedCapture {
                        source: crate::SelectedCommitCaptureError::ScoreMismatch,
                    }
                }
                Ok(_) => crate::PreLnsObjectivePrimaryError::SelectedFingerprintMismatch,
            };
            problem.undo_repair_assignment(undo);
            let _undo_observation = runtime.resources.observe("undos", 1);
            let restore_verification = objective
                .verify_and_reinstall(
                    problem,
                    prior_current,
                    prior_best,
                    prior_score,
                    prior_fingerprint.as_ref(),
                )
                .err();
            return Err(crate::PreLnsObjectiveTransactionError {
                primary,
                restore_verification,
            }
            .into());
        }
    };
    objective.install_selected(&committed, true);
    Ok(())
}
