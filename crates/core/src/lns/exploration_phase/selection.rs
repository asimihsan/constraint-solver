// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Evidence-aware exploration selection binding.

use crate::{DecisionEvidenceBoundedSelector, LnsLifecycleObserver};

use crate::lns::orchestrator::LnsProblem;

pub(super) struct ExplorationSweepContext {
    iteration: u64,
    seed: u64,
    rounds: u64,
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
        rounds: u64,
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
    if context.evidence_enabled {
        let result = selector.exploration_sweep_with_decision_evidence(
            problem,
            context.iteration,
            context.seed,
            context.rounds,
        )?;
        result.validate(context.rounds)?;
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
        return Ok(ExplorationSweepResult {
            neighborhoods: Some(result.neighborhoods),
            visits,
        });
    }
    Ok(ExplorationSweepResult {
        neighborhoods: selector.exploration_sweep(
            problem,
            context.iteration,
            context.seed,
            context.rounds,
        ),
        visits: Vec::new(),
    })
}
