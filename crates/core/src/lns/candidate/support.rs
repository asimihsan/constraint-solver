// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Candidate-state preparation and rejected-pool finalization.

use crate::repair::{RepairCandidates, RepairPoolReport};
use crate::{EvaluatedScore, LnsLifecycleObserver, RepairEvidence, StateFingerprint};

use super::{
    TrialEvaluation, finalize_proposal_decisions, rejected_feedback_outcome, report_parts,
    representative_rejected_index,
};
use crate::lns::{
    memory::LnsMemoryState,
    orchestrator::LnsProblem,
    outcome::{BuiltIterationContext, IterationOutcome, repaired_outcome},
};

pub(super) struct PostApplyFingerprints {
    pub report: Option<StateFingerprint>,
    pub lifecycle: Option<StateFingerprint>,
}

/// One current-state observation shared by every reversible trial in a pool.
///
/// A captured `None` means the domain has no fingerprint. It must not be
/// confused with an observation that was unnecessary and never performed.
pub(super) enum TrialFingerprintCapture {
    NotRequired,
    RollbackOnly(Option<StateFingerprint>),
    Reported(Option<StateFingerprint>),
}

impl TrialFingerprintCapture {
    pub(super) const fn report(&self) -> Option<&StateFingerprint> {
        match self {
            Self::Reported(fingerprint) => fingerprint.as_ref(),
            Self::NotRequired | Self::RollbackOnly(_) => None,
        }
    }

    pub(super) const fn rollback(&self) -> Option<&StateFingerprint> {
        match self {
            Self::Reported(fingerprint) | Self::RollbackOnly(fingerprint) => fingerprint.as_ref(),
            Self::NotRequired => None,
        }
    }
}

pub(super) fn post_apply_fingerprints<P>(
    problem: &P,
    execution: crate::LnsDecisionExecutionContext,
    retain_report: bool,
    retain_lifecycle: bool,
) -> PostApplyFingerprints
where
    P: LnsProblem,
{
    if matches!(
        execution,
        crate::LnsDecisionExecutionContext::Exploration(_)
    ) {
        let captured = problem.state_fingerprint();
        return PostApplyFingerprints {
            report: captured.clone(),
            lifecycle: retain_lifecycle.then_some(captured).flatten(),
        };
    }

    PostApplyFingerprints {
        report: retain_report.then(|| problem.state_fingerprint()).flatten(),
        lifecycle: retain_lifecycle
            .then(|| problem.state_fingerprint())
            .flatten(),
    }
}

pub(super) fn finish_rejected_candidates(
    context: BuiltIterationContext,
    trials: Vec<TrialEvaluation>,
    pool_report: Option<RepairPoolReport>,
    batch_evidence: Vec<RepairEvidence>,
    best_score: EvaluatedScore,
    observer: &mut dyn LnsLifecycleObserver,
) -> IterationOutcome {
    let representative_index = representative_rejected_index(&trials);
    let evaluations = finalize_proposal_decisions(&context, &best_score, &trials, observer);
    let representative = &trials[representative_index];
    // A rejected iteration never terminates the run. Repeat memory answers
    // "has this state been seen before", which disqualifies that candidate --
    // Sabharwal et al.'s "one does not gain anything by revisiting a terminal
    // state" prescribes not revisiting it, not abandoning the search. The next
    // iteration selects a different neighborhood and can reach fresh states, so
    // stagnation belongs to the ordinary `NoAcceptedMove` and restart paths.
    // Ending the run here spent the entire remaining budget on a single
    // repeated visit: it terminated five of eleven corpus diagrams, one of them
    // mid-descent having improved from 14 violations to 1.
    let stop_reason = None;
    let feedback_outcome = rejected_feedback_outcome(representative);
    repaired_outcome(
        report_parts(
            context,
            representative,
            evaluations,
            pool_report,
            batch_evidence,
            best_score,
        ),
        None,
        feedback_outcome,
        stop_reason,
    )
}

pub(super) fn prepare_trial_fingerprints<P>(
    problem: &P,
    candidates: &RepairCandidates,
    memory: &LnsMemoryState,
    execution: crate::LnsDecisionExecutionContext,
    verify_refusals: bool,
) -> TrialFingerprintCapture
where
    P: LnsProblem,
{
    let candidate_can_be_stale = candidates
        .iter()
        .any(|candidate| candidate.source.fingerprint.is_some());
    if matches!(
        execution,
        crate::LnsDecisionExecutionContext::Exploration(_)
    ) || memory.detects_repeats()
        || candidate_can_be_stale
    {
        return TrialFingerprintCapture::Reported(problem.state_fingerprint());
    }
    if verify_refusals {
        return TrialFingerprintCapture::RollbackOnly(problem.state_fingerprint());
    }
    TrialFingerprintCapture::NotRequired
}
