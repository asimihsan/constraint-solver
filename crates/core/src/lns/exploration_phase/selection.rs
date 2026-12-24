// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Evidence-aware exploration selection binding.

use crate::{DecisionEvidenceBoundedSelector, LnsLifecycleObserver, OperatorSelectionTranscript};

use crate::lns::{
    LnsPhaseRootContext, orchestrator::LnsProblem,
    phase_root_observation::PhaseRootObservationRuntime,
};
use crate::{EvaluatedScore, StateFingerprint};

pub(super) struct ExplorationSweepContext {
    iteration: u64,
    seed: u64,
    rounds: u32,
    evidence_enabled: bool,
    phase_kind: crate::LnsExplorationPhaseKind,
    phase_instance_ordinal: u64,
}

pub(super) struct ExplorationSweepResult {
    neighborhoods: Option<Vec<crate::Neighborhood>>,
    visits: Vec<crate::PendingNeighborhoodOperatorVisit>,
}

impl ExplorationSweepContext {
    pub(super) const fn new(
        iteration: u64,
        seed: u64,
        rounds: u32,
        evidence_enabled: bool,
        phase_kind: crate::LnsExplorationPhaseKind,
        phase_instance_ordinal: u64,
    ) -> Self {
        Self {
            iteration,
            seed,
            rounds,
            evidence_enabled,
            phase_kind,
            phase_instance_ordinal,
        }
    }
}

impl ExplorationSweepResult {
    pub(super) fn into_parts(
        self,
    ) -> (
        Option<Vec<crate::Neighborhood>>,
        Vec<crate::PendingNeighborhoodOperatorVisit>,
    ) {
        (self.neighborhoods, self.visits)
    }
}

pub(super) fn exploration_root_sweep<P, S>(
    selector: &mut S,
    problem: &P,
    context: &ExplorationSweepContext,
    observer: &mut dyn LnsLifecycleObserver,
    mut phase_root: Option<&mut PhaseRootObservationRuntime<'_, '_, P>>,
    (root_score, root_fingerprint): (&EvaluatedScore, &StateFingerprint),
) -> Result<ExplorationSweepResult, crate::OperatorSelectionTranscriptError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
{
    let root_context = phase_root.as_mut().map(|runtime| {
        let root_context = LnsPhaseRootContext {
            phase_kind: context.phase_kind,
            phase_instance_ordinal: context.phase_instance_ordinal,
            outer_iteration: context.iteration,
            root_score: root_score.clone(),
            root_fingerprint: root_fingerprint.clone(),
        };
        runtime.observe_plan(problem, &root_context, context.rounds);
        root_context
    });
    sweep_with_transcript(selector, problem, context, observer, |transcript| {
        if let Some((runtime, observed_root)) = phase_root.zip(root_context.as_ref()) {
            runtime.observe_sweep(observed_root, transcript);
        }
    })
}

pub(super) fn exploration_sweep<P, S>(
    selector: &mut S,
    problem: &P,
    context: &ExplorationSweepContext,
    observer: &mut dyn LnsLifecycleObserver,
) -> Result<ExplorationSweepResult, crate::OperatorSelectionTranscriptError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
{
    sweep_with_transcript(selector, problem, context, observer, |_| {})
}

fn sweep_with_transcript<P, S>(
    selector: &mut S,
    problem: &P,
    context: &ExplorationSweepContext,
    observer: &mut dyn LnsLifecycleObserver,
    observe_transcript: impl FnOnce(&OperatorSelectionTranscript),
) -> Result<ExplorationSweepResult, crate::OperatorSelectionTranscriptError>
where
    P: LnsProblem,
    S: DecisionEvidenceBoundedSelector<P>,
{
    let rounds = u64::from(context.rounds);
    if context.evidence_enabled {
        let result = selector.exploration_sweep_with_decision_evidence(
            problem,
            context.iteration,
            context.seed,
            rounds,
        )?;
        result.validate(rounds)?;
        let visits = observer.on_operator_selection_transcript(
            context.iteration,
            crate::LnsDecisionExecutionContext::Exploration(context.phase_kind),
            Some(context.phase_instance_ordinal),
            None,
            result.transcript.selection_ordinal,
            &result.transcript,
        );
        if visits.len() != result.neighborhoods.len() {
            return Err(crate::OperatorSelectionTranscriptError::InvalidDecisionEvidence);
        }
        observe_transcript(&result.transcript);
        return Ok(ExplorationSweepResult {
            neighborhoods: Some(result.neighborhoods),
            visits,
        });
    }
    Ok(ExplorationSweepResult {
        neighborhoods: selector.exploration_sweep(problem, context.iteration, context.seed, rounds),
        visits: Vec::new(),
    })
}
