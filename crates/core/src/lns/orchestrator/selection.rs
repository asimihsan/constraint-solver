// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Legacy selector adapter for shared orchestration.

use crate::{
    EvaluatedScore, LnsIterationReport, LnsOptions, Neighborhood, NeighborhoodFeedback,
    NeighborhoodSelector, SelectorId, StopReason,
};

/// What a phase that committed nothing means for the RUN.
///
/// These are two different situations and collapsing them into one stop reason
/// was a defect: a phase that probed and liked nothing says something about
/// this neighborhood, while a phase whose machinery could not participate says
/// something about the backend. Only the second is a reason to stop searching.
///
/// Naming them as separate variants rather than returning a bare `StopReason`
/// means the orchestrator cannot silently treat a barren phase as terminal
/// again -- it has to match, and a new decision must choose a side.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum PhaseExit {
    /// The phase is over; the run continues with ordinary iteration.
    EndPhase,
    /// The run cannot continue.
    EndRun(StopReason),
}

/// A phase decision that carries no commit.
///
/// Exists so [`phase_exit_for_decision`] cannot be handed `CommittedProbe`. It
/// previously took the full decision enum and mapped that arm to
/// `StopReason::IterationLimit` with a comment calling it unreachable -- a
/// placeholder that would have reported a wrong, plausible reason if the
/// contract ever broke. An unreachable arm returning a lie is worse than no
/// arm: it cannot be distinguished from a real iteration-limit stop.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BarrenPhase {
    /// No probe was eligible; the phase had nothing to try.
    NoEligibleProbes,
    /// The phase found no accepted probe it could restore.
    NoRestorableProbe,
    /// The phase machinery could not participate.
    Unavailable,
}

impl TryFrom<crate::LnsExplorationPhaseDecision> for BarrenPhase {
    /// The decision claimed a commit. Callers reach this only when the phase
    /// reported `CommittedProbe` while carrying no commit, which is an internal
    /// inconsistency rather than a search outcome.
    type Error = ();

    fn try_from(decision: crate::LnsExplorationPhaseDecision) -> Result<Self, Self::Error> {
        match decision {
            crate::LnsExplorationPhaseDecision::CommittedProbe => Err(()),
            crate::LnsExplorationPhaseDecision::NoEligibleProbes => Ok(Self::NoEligibleProbes),
            crate::LnsExplorationPhaseDecision::NoAcceptedProbe
            | crate::LnsExplorationPhaseDecision::NoRestorableAcceptedProbe => {
                Ok(Self::NoRestorableProbe)
            }
            crate::LnsExplorationPhaseDecision::UnsupportedSelector
            | crate::LnsExplorationPhaseDecision::UnsupportedContinuation
            | crate::LnsExplorationPhaseDecision::SnapshotUnavailable
            | crate::LnsExplorationPhaseDecision::FingerprintUnavailable
            | crate::LnsExplorationPhaseDecision::RestoreFailed => Ok(Self::Unavailable),
        }
    }
}

/// Classifies a phase that produced no commit.
///
/// Sabharwal et al.: nothing is gained by revisiting a terminal state -- which
/// is an argument for moving on, not for stopping. A phase that accepted no
/// probe has exhausted THAT phase's probes, and the ordinary selector has not
/// yet been asked anything. Ending the run there abandons the remaining
/// iteration budget while reporting infeasibility, which is a claim the
/// evidence does not support: `budgetExhausted: false` with zero iterations
/// used is a search that gave up with its whole allowance in hand.
pub(super) const fn phase_exit_for_decision(phase: BarrenPhase) -> PhaseExit {
    match phase {
        // The machinery could not participate. Continuing would re-enter the
        // same unavailable path every iteration.
        BarrenPhase::Unavailable => PhaseExit::EndRun(StopReason::BackendUnavailable),
        // Barren, not broken. The phase request is self-consuming, so the next
        // iteration necessarily takes the ordinary path rather than re-running
        // this phase.
        BarrenPhase::NoEligibleProbes | BarrenPhase::NoRestorableProbe => PhaseExit::EndPhase,
    }
}

#[cfg(test)]
#[path = "selection/phase_exit_tests.rs"]
mod phase_exit_tests;

pub(in crate::lns) fn with_selector_identity(
    mut neighborhood: Neighborhood,
    selector_id: &str,
) -> Neighborhood {
    if neighborhood.selector_id.is_none() {
        neighborhood.selector_id = Some(SelectorId::from(selector_id));
    }
    neighborhood
}

pub(super) fn improved_best_score(
    report: &LnsIterationReport,
    best_score: &EvaluatedScore,
    best_before_iteration: Vec<i64>,
) -> bool {
    report.accepted && best_score.score.values() < best_before_iteration.as_slice()
}

pub(super) fn target_reached(score: &EvaluatedScore, options: &LnsOptions) -> bool {
    options
        .target_score
        .as_ref()
        .is_some_and(|target| score.score.values() <= target.score.values())
}

pub(super) struct OrdinarySelector<'selector, S>(&'selector mut S);

impl<'selector, S> OrdinarySelector<'selector, S> {
    pub(super) const fn new(selector: &'selector mut S) -> Self {
        Self(selector)
    }
}

impl<P, S> NeighborhoodSelector<P> for OrdinarySelector<'_, S>
where
    S: NeighborhoodSelector<P>,
{
    fn selector_id(&self) -> &str {
        self.0.selector_id()
    }

    fn repair_pool_bound_capability(&self) -> crate::RepairPoolBoundCapability {
        self.0.repair_pool_bound_capability()
    }

    fn selected_repair_pool_bound(
        &self,
        neighborhood: &Neighborhood,
    ) -> Option<crate::RepairPoolOptions> {
        self.0.selected_repair_pool_bound(neighborhood)
    }

    fn select(&mut self, problem: &P, iteration: u64, seed: u64) -> Option<Neighborhood> {
        self.0.select(problem, iteration, seed)
    }

    fn exploration_sweep(
        &mut self,
        problem: &P,
        iteration: u64,
        seed: u64,
        rounds: u64,
    ) -> Option<Vec<Neighborhood>> {
        self.0.exploration_sweep(problem, iteration, seed, rounds)
    }

    fn feedback(&mut self, feedback: &NeighborhoodFeedback) {
        self.0.feedback(feedback);
    }
}

impl<P, S> crate::DecisionEvidenceBoundedSelector<P> for OrdinarySelector<'_, S>
where
    S: NeighborhoodSelector<P>,
{
    fn decision_evidence_proposal_bound(
        &self,
        _options: &LnsOptions,
    ) -> Result<crate::ProposalRealizationBound, crate::ProposalRealizationBoundError> {
        Err(crate::ProposalRealizationBoundError::EmptyPortfolio)
    }
}
