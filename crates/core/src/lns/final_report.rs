// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Final LNS report assembly.

#![expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "the focused terminal-restore submodule consumes explicit internal transfer fields"
)]

#[path = "final_report/terminal.rs"]
mod terminal;

use crate::{
    EvaluatedScore, EvaluationStatus, LnsLifecycleObserver, LnsLifecycleRestoreOutcome,
    LnsSearchObservation, SearchOutcome, StopReason,
};

use super::{
    LnsExplorationPhaseReport, LnsFinalStateOutcome, LnsFinalStatePolicy, LnsFinalStateReport,
    LnsIterationReport, LnsOptions, LnsReport, LnsStateRestoreError, LnsStateSnapshotStatus,
    archive::LnsArchiveState,
    objective_evidence::{ObjectiveRuntimeAuthority, StoredObjectiveState},
    orchestrator::LnsProblem,
    report::LNS_REPORT_SCHEMA_VERSION,
    score_state::{LnsScoreRole, LnsScoreStateError, validate_lns_score},
};

#[expect(
    clippy::field_scoped_visibility_modifiers,
    reason = "internal final-report transfer record is assembled by the orchestrator module"
)]
pub(super) struct FinishedLns<StateSnapshot> {
    pub(super) seed_score: EvaluatedScore,
    pub(super) current_score: EvaluatedScore,
    pub(super) current_origin: crate::LnsReturnedStateOrigin,
    pub(super) prior_accepted_before_residue: Option<EvaluatedScore>,
    pub(super) best_score: EvaluatedScore,
    pub(super) best_state: BestStateSnapshot<StateSnapshot>,
    pub(super) archive: LnsArchiveState<StateSnapshot>,
    pub(super) accepted_count: u64,
    pub(super) rejected_count: u64,
    pub(super) stop_reason: StopReason,
    pub(super) iterations: Vec<LnsIterationReport>,
    pub(super) exploration_phases: Vec<LnsExplorationPhaseReport>,
    pub(super) terminal_selector_ineligible_iteration: Option<u64>,
}

#[derive(Clone)]
pub(in crate::lns) struct IdentifiedSnapshot<S> {
    state: S,
    fingerprint: Option<crate::StateFingerprint>,
}

impl<S> IdentifiedSnapshot<S> {
    pub(in crate::lns) const fn new(
        state: S,
        fingerprint: Option<crate::StateFingerprint>,
    ) -> Self {
        Self { state, fingerprint }
    }

    fn capture<P: LnsProblem<StateSnapshot = S>>(problem: &P) -> Option<Self> {
        problem
            .snapshot_state()
            .map(|state| Self::new(state, problem.state_fingerprint()))
    }

    fn capture_before_restore<P: LnsProblem<StateSnapshot = S>>(
        problem: &P,
    ) -> (Option<Self>, Option<crate::StateFingerprint>) {
        let snapshot = Self::capture(problem);
        let fingerprint = snapshot.as_ref().map_or_else(
            || problem.state_fingerprint(),
            |live| live.fingerprint.clone(),
        );
        (snapshot, fingerprint)
    }
}

pub(super) struct BestStateSnapshot<StateSnapshot> {
    pub(super) snapshot: Option<IdentifiedSnapshot<StateSnapshot>>,
    pub(super) status: LnsStateSnapshotStatus,
    pub(super) origin: Option<crate::LnsProposalOriginToken>,
    pub(super) state_origin: crate::LnsReturnedStateOrigin,
    pub(super) objective_state: Option<StoredObjectiveState>,
}

impl<StateSnapshot> BestStateSnapshot<StateSnapshot> {
    pub(super) fn new<P>(
        problem: &P,
        policy: LnsFinalStatePolicy,
        objective_state: Option<StoredObjectiveState>,
        state_origin: crate::LnsReturnedStateOrigin,
    ) -> Self
    where
        P: LnsProblem<StateSnapshot = StateSnapshot>,
    {
        if policy == LnsFinalStatePolicy::LastAccepted {
            return Self {
                snapshot: None,
                status: LnsStateSnapshotStatus::NotRequested,
                origin: None,
                state_origin,
                objective_state: None,
            };
        }
        let snapshot = IdentifiedSnapshot::capture(problem);
        let status = snapshot_status(snapshot.as_ref());
        Self {
            snapshot,
            status,
            origin: None,
            state_origin,
            objective_state,
        }
    }

    pub(super) fn record<P>(
        &mut self,
        problem: &P,
        origin: Option<crate::LnsProposalOriginToken>,
        state_origin: crate::LnsReturnedStateOrigin,
        objective_state: Option<StoredObjectiveState>,
    ) where
        P: LnsProblem<StateSnapshot = StateSnapshot>,
    {
        if self.status == LnsStateSnapshotStatus::NotRequested {
            return;
        }
        self.snapshot = IdentifiedSnapshot::capture(problem);
        self.status = snapshot_status(self.snapshot.as_ref());
        self.origin = origin;
        self.state_origin = state_origin;
        self.objective_state = objective_state;
    }

    pub(super) fn record_snapshot(
        &mut self,
        snapshot: Option<IdentifiedSnapshot<StateSnapshot>>,
        origin: Option<crate::LnsProposalOriginToken>,
        state_origin: crate::LnsReturnedStateOrigin,
        objective_state: Option<StoredObjectiveState>,
    ) {
        if self.status == LnsStateSnapshotStatus::NotRequested {
            return;
        }
        self.status = snapshot_status(snapshot.as_ref());
        self.snapshot = snapshot;
        self.origin = origin;
        self.state_origin = state_origin;
        self.objective_state = objective_state;
    }
}

pub(super) fn finish_report<P: LnsProblem>(
    problem: &mut P,
    options: LnsOptions,
    mut finished: FinishedLns<P::StateSnapshot>,
    observer: &mut dyn LnsLifecycleObserver,
    objective_authority: &mut ObjectiveRuntimeAuthority<'_, P>,
) -> Result<LnsReport, crate::LnsRunError> {
    if finished.stop_reason == StopReason::IterationLimit
        && finished.accepted_count == 0
        && finished.iterations.iter().any(|step| !step.accepted)
    {
        finished.stop_reason = StopReason::NoAcceptedMove;
    }
    // Checkpoint attribution only replaces default horizon exhaustion.
    if finished.stop_reason == StopReason::IterationLimit
        && options.budget.effective_iteration_bound() < options.budget.max_iterations
    {
        finished.stop_reason = StopReason::CheckpointReached;
    }
    problem.observe_search(LnsSearchObservation::BeforeTerminalRestore {
        completed_iterations: finished
            .iterations
            .last()
            .map_or(0, |step| step.iteration + 1),
        stop_reason: finished.stop_reason,
        current_score: &finished.current_score,
        current_origin: &finished.current_origin,
    });
    let best_origin = finished.best_state.origin.clone();
    let best_state_origin = finished.best_state.state_origin.clone();
    let (resolution, latest_accepted_score) = match finished.prior_accepted_before_residue {
        Some(latest_accepted) => (
            FinalStateResolution {
                report: LnsFinalStateReport {
                    policy: options.final_state_policy,
                    snapshot_status: finished.best_state.status,
                    outcome: LnsFinalStateOutcome::UnverifiedArchiveRecovery,
                },
                returned_score: finished.current_score,
            },
            latest_accepted,
        ),
        None => (
            terminal::final_state_resolution(
                problem,
                options.final_state_policy,
                &finished.current_score,
                &finished.best_score,
                finished.best_state,
                observer,
                objective_authority,
            )?,
            finished.current_score,
        ),
    };
    let FinalStateResolution {
        report: final_state,
        returned_score,
    } = resolution;
    let archive = finished.archive.finish();
    let returned_state_origin = match final_state.outcome {
        LnsFinalStateOutcome::RestoredBestKnown => best_state_origin,
        LnsFinalStateOutcome::LatestAccepted
        | LnsFinalStateOutcome::SnapshotUnavailable
        | LnsFinalStateOutcome::UnverifiedArchiveRecovery => finished.current_origin,
        LnsFinalStateOutcome::RestoreUnsupported
        | LnsFinalStateOutcome::RestoreRejected
        | LnsFinalStateOutcome::RestoredScoreMismatch
        | LnsFinalStateOutcome::RestoredFingerprintMismatch
        | LnsFinalStateOutcome::RestoredModelInfeasible => {
            crate::LnsReturnedStateOrigin::UnverifiedTerminalRecovery
        }
    };
    let outcome = if finished.best_score.status == EvaluationStatus::ModelFeasible {
        SearchOutcome::BestKnown
    } else {
        SearchOutcome::Unknown
    };
    Ok(LnsReport {
        schema_version: LNS_REPORT_SCHEMA_VERSION,
        fixture: problem.fixture_name().to_owned(),
        seed: options.budget.seed,
        budget_iterations: options.budget.max_iterations,
        evidence_kind: options.evidence_kind,
        seed_score: finished.seed_score,
        latest_accepted_score,
        returned_score,
        returned_state_origin,
        best_score: finished.best_score,
        best_origin,
        final_state,
        archive,
        exploration_phases: finished.exploration_phases,
        accepted_count: finished.accepted_count,
        rejected_count: finished.rejected_count,
        outcome,
        stop_reason: finished.stop_reason,
        top_violations: problem.top_violations(options.violation_limit),
        iterations: finished.iterations,
        terminal_selector_ineligible_iteration: finished.terminal_selector_ineligible_iteration,
        decision_stream: None,
        pre_lns_selections: Vec::new(),
        pre_lns_resources: None,
    })
}

pub(super) struct FinalStateResolution {
    pub(super) report: LnsFinalStateReport,
    pub(super) returned_score: EvaluatedScore,
}

#[expect(
    clippy::too_many_lines,
    reason = "terminal restore keeps all policy outcomes and their lifecycle records together"
)]
pub(super) fn final_state_resolution_disabled<P: LnsProblem>(
    problem: &mut P,
    policy: LnsFinalStatePolicy,
    latest_accepted_score: &EvaluatedScore,
    best_score: &EvaluatedScore,
    best_state: BestStateSnapshot<P::StateSnapshot>,
    observer: &mut dyn LnsLifecycleObserver,
) -> Result<FinalStateResolution, LnsScoreStateError> {
    if policy == LnsFinalStatePolicy::LastAccepted || latest_accepted_score == best_score {
        return Ok(FinalStateResolution {
            report: LnsFinalStateReport {
                policy,
                snapshot_status: best_state.status,
                outcome: LnsFinalStateOutcome::LatestAccepted,
            },
            returned_score: latest_accepted_score.clone(),
        });
    }

    let Some(snapshot) = best_state.snapshot else {
        return Ok(FinalStateResolution {
            report: LnsFinalStateReport {
                policy,
                snapshot_status: best_state.status,
                outcome: LnsFinalStateOutcome::SnapshotUnavailable,
            },
            returned_score: latest_accepted_score.clone(),
        });
    };

    let (latest_snapshot, pre_fingerprint) = IdentifiedSnapshot::capture_before_restore(problem);
    let source = crate::LnsLifecycleRestoreSource::TerminalBestKnown {
        policy,
        target_score: best_score.clone(),
    };
    let pre_score = problem.current_score();
    let requested = problem.restore_state(snapshot.state);
    let observed = if requested.is_ok() {
        problem.current_score()
    } else {
        pre_score.clone()
    };
    let validation = validate_lns_score(
        &observed,
        LnsScoreRole::Restored,
        Some(best_score.score.schema().identity()),
    );
    let (outcome, requested_outcome) = match requested {
        Ok(()) if validation.is_err() || observed != *best_score => (
            LnsFinalStateOutcome::RestoredScoreMismatch,
            LnsLifecycleRestoreOutcome::ScoreMismatch,
        ),
        Ok(())
            if snapshot.fingerprint.is_some()
                && problem.state_fingerprint() != snapshot.fingerprint =>
        {
            (
                LnsFinalStateOutcome::RestoredFingerprintMismatch,
                LnsLifecycleRestoreOutcome::FingerprintMismatch,
            )
        }
        Ok(()) => (
            LnsFinalStateOutcome::RestoredBestKnown,
            LnsLifecycleRestoreOutcome::Restored,
        ),
        Err(LnsStateRestoreError::Unsupported) => (
            LnsFinalStateOutcome::RestoreUnsupported,
            LnsLifecycleRestoreOutcome::Unsupported,
        ),
        Err(LnsStateRestoreError::Rejected) => (
            LnsFinalStateOutcome::RestoreRejected,
            LnsLifecycleRestoreOutcome::Rejected,
        ),
    };
    terminal::observe_terminal_restore(
        observer,
        problem,
        pre_fingerprint,
        pre_score.clone().into(),
        source.clone(),
        requested_outcome,
        false,
        observed.clone().into(),
    );
    if outcome == LnsFinalStateOutcome::RestoredBestKnown {
        return Ok(FinalStateResolution {
            report: LnsFinalStateReport {
                policy,
                snapshot_status: best_state.status,
                outcome,
            },
            returned_score: observed,
        });
    }

    let compensation_pre_fingerprint = problem.state_fingerprint();
    let (returned_score, compensation_outcome) =
        restore_latest_accepted(problem, latest_snapshot, &pre_score);
    terminal::observe_terminal_restore(
        observer,
        problem,
        compensation_pre_fingerprint,
        observed.into(),
        source,
        compensation_outcome,
        true,
        returned_score.clone().into(),
    );
    validation?;
    validate_lns_score(
        &returned_score,
        LnsScoreRole::Current,
        Some(latest_accepted_score.score.schema().identity()),
    )?;
    Ok(FinalStateResolution {
        report: LnsFinalStateReport {
            policy,
            snapshot_status: best_state.status,
            outcome,
        },
        returned_score,
    })
}

fn restore_latest_accepted<P: LnsProblem>(
    problem: &mut P,
    latest_snapshot: Option<IdentifiedSnapshot<P::StateSnapshot>>,
    expected_score: &EvaluatedScore,
) -> (EvaluatedScore, LnsLifecycleRestoreOutcome) {
    let Some(snapshot) = latest_snapshot else {
        return (
            problem.current_score(),
            LnsLifecycleRestoreOutcome::NotAttempted,
        );
    };
    let result = problem.restore_state(snapshot.state);
    let score = problem.current_score();
    let outcome = match result {
        Ok(()) if score != *expected_score => LnsLifecycleRestoreOutcome::ScoreMismatch,
        Ok(())
            if snapshot.fingerprint.is_some()
                && problem.state_fingerprint() != snapshot.fingerprint =>
        {
            LnsLifecycleRestoreOutcome::FingerprintMismatch
        }
        Ok(()) => LnsLifecycleRestoreOutcome::CompensatedLatestAccepted,
        Err(LnsStateRestoreError::Unsupported) => LnsLifecycleRestoreOutcome::Unsupported,
        Err(LnsStateRestoreError::Rejected) => LnsLifecycleRestoreOutcome::Rejected,
    };
    (score, outcome)
}

const fn snapshot_status<StateSnapshot>(
    snapshot: Option<&StateSnapshot>,
) -> LnsStateSnapshotStatus {
    if snapshot.is_some() {
        LnsStateSnapshotStatus::Available
    } else {
        LnsStateSnapshotStatus::Unavailable
    }
}
