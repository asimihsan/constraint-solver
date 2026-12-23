// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Internal objective score authority and coherent snapshot state.

use crate::{
    EvaluatedScore, LnsOperatorAction, LnsRestoreScore, RepairCandidateObjectiveEvidence,
    StateFingerprint, ValidatedObjectiveObservationContract, ValidatedObjectiveObservationSnapshot,
};

use super::{super::LnsProblem, ObjectiveStateEvaluator};
use crate::lns::{LnsRunError, ObjectiveRestoreCaptureError, SelectedCommitCaptureError};

/// One authoritative score with its validated snapshot, when capture is enabled.
pub(in crate::lns) struct AuthoritativeObjectiveState {
    pub score: EvaluatedScore,
    pub snapshot: Option<ValidatedObjectiveObservationSnapshot>,
}

/// A refusal is recoverable only at a reversible trial boundary.
pub(super) enum TrialCapture {
    Evaluated(AuthoritativeObjectiveState),
    Refused(super::DeclaredTrialRefusal),
}

#[derive(Clone, Debug)]
pub(in crate::lns) struct StoredObjectiveState {
    pub score: EvaluatedScore,
    pub snapshot: ValidatedObjectiveObservationSnapshot,
}

/// One restore attempt, including the independently observed score when available.
pub(in crate::lns) struct ObjectiveRestoreObservation {
    pub score: LnsRestoreScore,
    pub verification: Result<(), ObjectiveRestoreCaptureError>,
}

/// The single score-evaluation authority for one LNS run.
pub(in crate::lns) struct ObjectiveRuntimeAuthority<'authority, P>
where
    P: LnsProblem,
{
    contract: Option<ValidatedObjectiveObservationContract>,
    evaluator: Option<&'authority mut dyn ObjectiveStateEvaluator<P>>,
    current: Option<StoredObjectiveState>,
    best: Option<StoredObjectiveState>,
}

impl<P> ObjectiveRuntimeAuthority<'_, P>
where
    P: LnsProblem,
{
    pub(in crate::lns) const fn disabled() -> Self {
        Self {
            contract: None,
            evaluator: None,
            current: None,
            best: None,
        }
    }
}

impl<'authority, P> ObjectiveRuntimeAuthority<'authority, P>
where
    P: LnsProblem,
{
    pub(in crate::lns) const fn is_enabled(&self) -> bool {
        self.contract.is_some()
    }

    pub(in crate::lns) fn enabled(
        contract: ValidatedObjectiveObservationContract,
        evaluator: &'authority mut dyn ObjectiveStateEvaluator<P>,
    ) -> Self {
        Self {
            contract: Some(contract),
            evaluator: Some(evaluator),
            current: None,
            best: None,
        }
    }

    pub(in crate::lns) fn capture_run_start(
        &mut self,
        problem: &P,
    ) -> Result<AuthoritativeObjectiveState, LnsRunError> {
        let state = self.capture(problem)?;
        if let Some(snapshot) = state.snapshot.as_ref() {
            let stored = StoredObjectiveState {
                score: state.score.clone(),
                snapshot: snapshot.clone(),
            };
            self.current = Some(stored.clone());
            self.best = Some(stored);
        }
        Ok(state)
    }

    pub(super) fn capture_trial(&mut self, problem: &P) -> Result<TrialCapture, LnsRunError> {
        match self.capture(problem) {
            Ok(state) => Ok(TrialCapture::Evaluated(state)),
            Err(LnsRunError::ObjectiveCapture(
                super::ObjectiveObservationCaptureError::TrialRefused { refusal },
            )) => Ok(TrialCapture::Refused(refusal)),
            Err(error) => Err(error),
        }
    }

    /// Verifies the restored state before reinstalling its objective pairs.
    /// Pair installation is unconditional: a failed verification is fatal and
    /// must never leave the authority pointing at an applied trial.
    pub(in crate::lns) fn verify_and_reinstall(
        &mut self,
        problem: &P,
        prior_current: Option<StoredObjectiveState>,
        prior_best: Option<StoredObjectiveState>,
        prior_score: &EvaluatedScore,
        prior_fingerprint: Option<&crate::StateFingerprint>,
    ) -> Result<(), ObjectiveRestoreCaptureError> {
        let mut verification = if self.is_enabled() {
            self.capture_restored_pair(problem).and_then(|restored| {
                let expected = prior_current
                    .as_ref()
                    .ok_or(ObjectiveRestoreCaptureError::MissingStoredPair)?;
                let actual = restored
                    .as_ref()
                    .ok_or(ObjectiveRestoreCaptureError::MissingStoredPair)?;
                Self::compare_restored_pair(actual, expected)
            })
        } else {
            Ok(())
        };
        self.install_pairs(prior_current, prior_best);
        if verification.is_ok() && problem.current_score() != *prior_score {
            verification = Err(ObjectiveRestoreCaptureError::ScoreMismatch);
        }
        if verification.is_ok()
            && prior_fingerprint.is_some()
            && problem.state_fingerprint().as_ref() != prior_fingerprint
        {
            verification = Err(ObjectiveRestoreCaptureError::FingerprintMismatch);
        }
        verification
    }

    pub(in crate::lns) fn lifecycle_current_score(&self, problem: &P) -> EvaluatedScore {
        self.current
            .as_ref()
            .map_or_else(|| problem.current_score(), |state| state.score.clone())
    }

    pub(in crate::lns) fn current_pair(&self) -> Option<StoredObjectiveState> {
        self.current.clone()
    }

    pub(in crate::lns) fn best_pair(&self) -> Option<StoredObjectiveState> {
        self.best.clone()
    }

    pub(in crate::lns) fn proposal_evidence(
        &self,
        candidate: Option<&ValidatedObjectiveObservationSnapshot>,
        action: Option<&LnsOperatorAction>,
    ) -> Result<Option<RepairCandidateObjectiveEvidence>, LnsRunError> {
        let Some(contract) = self.contract.as_ref() else {
            return Ok(None);
        };
        let current = self
            .current
            .as_ref()
            .ok_or(LnsRunError::ObjectiveRuntimePairMissing)?;
        let best = self
            .best
            .as_ref()
            .ok_or(LnsRunError::ObjectiveRuntimePairMissing)?;
        let owned_deltas = match (candidate, action) {
            (Some(candidate_snapshot), Some(selected_action)) => {
                crate::compute_owned_objective_deltas(
                    contract,
                    &current.snapshot,
                    candidate_snapshot,
                    selected_action,
                )?
            }
            (None, _) => Vec::new(),
            (Some(_candidate), None) => Vec::new(),
        };
        Ok(Some(RepairCandidateObjectiveEvidence {
            current: current.snapshot.clone(),
            candidate: candidate.cloned(),
            best_so_far: best.snapshot.clone(),
            owned_deltas,
        }))
    }

    pub(in crate::lns) fn install_pairs(
        &mut self,
        current: Option<StoredObjectiveState>,
        best: Option<StoredObjectiveState>,
    ) {
        self.current = current;
        self.best = best;
    }

    pub(in crate::lns) fn capture_restored_pair(
        &mut self,
        problem: &P,
    ) -> Result<Option<StoredObjectiveState>, ObjectiveRestoreCaptureError> {
        let Some(contract) = self.contract.as_ref() else {
            return Ok(None);
        };
        let evaluator =
            self.evaluator
                .as_deref_mut()
                .ok_or_else(|| ObjectiveRestoreCaptureError::Capture {
                    source: super::ObjectiveObservationCaptureError::evaluation_failed(
                        "objective evaluator unavailable",
                    ),
                })?;
        let evaluated = evaluator
            .evaluate(problem, contract)
            .map_err(|source| ObjectiveRestoreCaptureError::Capture { source })?;
        let snapshot = contract
            .validate_snapshot(&evaluated.snapshot, &evaluated.score)
            .map_err(|source| ObjectiveRestoreCaptureError::InvalidLedger { source })?;
        Ok(Some(StoredObjectiveState {
            score: evaluated.score,
            snapshot,
        }))
    }

    pub(in crate::lns) fn restore_observed(
        &mut self,
        problem: &mut P,
        snapshot: Option<P::StateSnapshot>,
        pre_score: &LnsRestoreScore,
        expected: &StoredObjectiveState,
        fingerprint: Option<&StateFingerprint>,
    ) -> ObjectiveRestoreObservation {
        let attempted = snapshot
            .ok_or(ObjectiveRestoreCaptureError::CompensationSnapshotUnavailable)
            .and_then(|state| {
                problem
                    .restore_state(state)
                    .map_err(ObjectiveRestoreCaptureError::from)
            });
        if let Err(error) = attempted {
            // The domain contract leaves the state unchanged on a rejected restore.
            return ObjectiveRestoreObservation {
                score: pre_score.clone(),
                verification: Err(error),
            };
        }
        let actual = match self
            .capture_restored_pair(problem)
            .and_then(|capture| capture.ok_or(ObjectiveRestoreCaptureError::MissingStoredPair))
        {
            Ok(actual) => actual,
            Err(error) => {
                return ObjectiveRestoreObservation {
                    score: LnsRestoreScore::Unavailable(Box::new(error.clone())),
                    verification: Err(error),
                };
            }
        };
        let verification = Self::compare_restored_pair(&actual, expected).and_then(|()| {
            if fingerprint.is_some() && problem.state_fingerprint().as_ref() != fingerprint {
                return Err(ObjectiveRestoreCaptureError::FingerprintMismatch);
            }
            Ok(())
        });
        ObjectiveRestoreObservation {
            score: LnsRestoreScore::Observed(actual.score),
            verification,
        }
    }

    pub(in crate::lns) fn compare_restored_pair(
        actual: &StoredObjectiveState,
        expected: &StoredObjectiveState,
    ) -> Result<(), ObjectiveRestoreCaptureError> {
        if actual.score != expected.score {
            return Err(ObjectiveRestoreCaptureError::ScoreMismatch);
        }
        if actual.snapshot != expected.snapshot {
            return Err(ObjectiveRestoreCaptureError::SnapshotMismatch);
        }
        Ok(())
    }

    pub(in crate::lns) fn capture_selected(
        &mut self,
        problem: &P,
        expected_score: &EvaluatedScore,
        expected_snapshot: Option<&ValidatedObjectiveObservationSnapshot>,
        observe_disabled_score: bool,
    ) -> Result<AuthoritativeObjectiveState, SelectedCommitCaptureError> {
        let Some(contract) = self.contract.as_ref() else {
            return Ok(AuthoritativeObjectiveState {
                score: if observe_disabled_score {
                    problem.current_score()
                } else {
                    expected_score.clone()
                },
                snapshot: None,
            });
        };
        let validated_expected_snapshot =
            expected_snapshot.ok_or(SelectedCommitCaptureError::MissingTrialSnapshot)?;
        let evaluator =
            self.evaluator
                .as_deref_mut()
                .ok_or_else(|| SelectedCommitCaptureError::Capture {
                    source: super::ObjectiveObservationCaptureError::evaluation_failed(
                        "objective evaluator unavailable",
                    ),
                })?;
        let evaluated = evaluator
            .evaluate(problem, contract)
            .map_err(|source| SelectedCommitCaptureError::Capture { source })?;
        let snapshot = contract
            .validate_snapshot(&evaluated.snapshot, &evaluated.score)
            .map_err(|source| SelectedCommitCaptureError::InvalidLedger { source })?;
        if &evaluated.score != expected_score {
            return Err(SelectedCommitCaptureError::ScoreMismatch);
        }
        if &snapshot != validated_expected_snapshot {
            return Err(SelectedCommitCaptureError::SnapshotMismatch);
        }
        Ok(AuthoritativeObjectiveState {
            score: evaluated.score,
            snapshot: Some(snapshot),
        })
    }

    pub(in crate::lns) fn install_selected(
        &mut self,
        state: &AuthoritativeObjectiveState,
        best_improved: bool,
    ) {
        let Some(snapshot) = state.snapshot.as_ref() else {
            return;
        };
        let stored = StoredObjectiveState {
            score: state.score.clone(),
            snapshot: snapshot.clone(),
        };
        self.current = Some(stored.clone());
        if best_improved {
            self.best = Some(stored);
        }
    }

    fn capture(&mut self, problem: &P) -> Result<AuthoritativeObjectiveState, LnsRunError> {
        let Some(contract) = self.contract.as_ref() else {
            return Ok(AuthoritativeObjectiveState {
                score: problem.current_score(),
                snapshot: None,
            });
        };
        let evaluator = self
            .evaluator
            .as_deref_mut()
            .ok_or(LnsRunError::ObjectiveEvaluatorRequired)?;
        let evaluated = evaluator.evaluate(problem, contract)?;
        let snapshot = contract.validate_snapshot(&evaluated.snapshot, &evaluated.score)?;
        Ok(AuthoritativeObjectiveState {
            score: evaluated.score,
            snapshot: Some(snapshot),
        })
    }
}
