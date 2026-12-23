// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Returned-state origin transitions at live-state mutation boundaries.

use super::{LnsRunError, LnsStateOriginTransition};

pub(super) fn verify_exploration_recovery(
    problem: &impl super::LnsProblem,
    phase: &crate::LnsExplorationPhaseReport,
) -> Result<(), LnsRunError> {
    if phase.decision != crate::LnsExplorationPhaseDecision::RestoreFailed {
        return Ok(());
    }
    let observed_score = problem.current_score();
    let observed_fingerprint = problem.state_fingerprint();
    if observed_score == phase.root_score
        && phase.root_fingerprint.is_some()
        && phase.root_fingerprint == observed_fingerprint
    {
        return Ok(());
    }
    Err(LnsRunError::ExplorationRootUnverified {
        iteration: phase.iteration,
        expected_score: Box::new(phase.root_score.clone()),
        observed_score: Box::new(observed_score),
        expected_fingerprint: phase.root_fingerprint.clone(),
        observed_fingerprint,
    })
}

pub(super) fn restored(
    events: &[crate::LnsArchiveEvent],
) -> Result<Option<crate::LnsReturnedStateOrigin>, LnsRunError> {
    use crate::{LnsArchiveEventKind, LnsArchiveRestoreOutcome};
    let transition = events
        .iter()
        .rev()
        .find(|event| event.kind == LnsArchiveEventKind::RestoreCompleted);
    let Some(event) = transition else {
        return Ok(None);
    };
    match event.restore_outcome {
        Some(LnsArchiveRestoreOutcome::Restored) => {}
        None
        | Some(
            LnsArchiveRestoreOutcome::NoEligibleEntry
            | LnsArchiveRestoreOutcome::NotAttempted
            | LnsArchiveRestoreOutcome::RestoreUnsupported
            | LnsArchiveRestoreOutcome::RestoreRejected
            | LnsArchiveRestoreOutcome::RestoredScoreMismatch
            | LnsArchiveRestoreOutcome::RestoredFingerprintMismatch
            | LnsArchiveRestoreOutcome::RestoredModelInfeasible,
        ) => return Ok(None),
    }
    let origin =
        event
            .entry_originating_proposal
            .as_ref()
            .ok_or(LnsRunError::MissingStateOrigin {
                transition: LnsStateOriginTransition::ArchiveRestore,
            })?;
    Ok(Some(crate::LnsReturnedStateOrigin::proposal(origin)))
}
