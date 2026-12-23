// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Min-conflicts repair driven by a preflight-admitted exact-k scorer.

use crate::conflict::VariableId;
use crate::lns::{
    AttemptedRepair, ConstructedRepair, DestroyActionProblem, ProducerPhase, RealizedRepair,
    Repair, RepairContext, RepairResult, RepairSelection, SelectionContext,
};
use crate::variable_selection::{
    ReadyScorer, ScoreFreed, ScoredSelectionOutcome, ScoredSelectionWorkspace,
    VariableSelectionDomain, with_scored_variables,
};

use super::repair::select_matching_destroy_action;
use super::{
    AccountScoredRealization, MinConflictsProblem, MinConflictsRepairBuffers, materialize,
    run_sequential_backend,
};

/// A min-conflicts repair whose destroy set comes from a validated exact-k
/// scorer. The scorer capability can only be constructed after preflight.
#[derive(Clone, Debug)]
pub struct ScoredMinConflictsRepair<S> {
    scorer: ReadyScorer<S>,
    meter: Option<super::ProbeMeter>,
}

/// Run-local workspace for [`ScoredMinConflictsRepair`].
#[derive(Debug)]
pub struct ScoredMinConflictsWorkspace<W, V> {
    selection: ScoredSelectionWorkspace<W>,
    repair: MinConflictsRepairBuffers<V>,
}

impl<W, V> ScoredMinConflictsWorkspace<W, V> {
    /// Creates a scored-selection workspace with scorer scratch `workspace`.
    #[must_use]
    pub fn new(workspace: W) -> Self {
        Self {
            selection: ScoredSelectionWorkspace::new(workspace),
            repair: MinConflictsRepairBuffers::default(),
        }
    }
}

impl<W: Default, V> Default for ScoredMinConflictsWorkspace<W, V> {
    fn default() -> Self {
        Self::new(W::default())
    }
}

impl<S> ScoredMinConflictsRepair<S> {
    /// Creates a scored repair from a preflight-admitted scorer.
    #[must_use]
    pub const fn new(scorer: ReadyScorer<S>) -> Self {
        Self {
            scorer,
            meter: None,
        }
    }

    /// The same repair, charging every candidate probe to `meter`.
    #[must_use]
    pub fn metered(self, meter: super::ProbeMeter) -> Self {
        Self {
            meter: Some(meter),
            ..self
        }
    }
}

impl<P, S> Repair<P> for ScoredMinConflictsRepair<S>
where
    P: MinConflictsProblem
        + VariableSelectionDomain
        + DestroyActionProblem
        + AccountScoredRealization<S>,
    S: ScoreFreed<P>,
{
    type Workspace = ScoredMinConflictsWorkspace<S::Workspace, P::Value>;

    fn new_workspace(&self) -> Self::Workspace {
        ScoredMinConflictsWorkspace::new(S::Workspace::default())
    }

    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, P>,
        _workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, P>
    where
        P::ActionEvidence: 'menu,
    {
        select_matching_destroy_action(context)
    }

    fn repair(
        &self,
        context: RepairContext<'_, P>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<P> {
        let RepairContext {
            problem,
            current,
            destroy,
            requested,
            rng,
        } = context;
        with_scored_variables(
            problem,
            current,
            &self.scorer,
            destroy,
            &mut workspace.selection,
            |outcome| match outcome {
                ScoredSelectionOutcome::DomainTooSmall { cause } => {
                    RepairResult::RealizationUnavailable {
                        cause: problem.scored_domain_too_small(cause),
                    }
                }
                ScoredSelectionOutcome::Abstained { work } => RepairResult::RealizationPassed {
                    used: problem.scored_abstained(work.into_evidence()),
                },
                ScoredSelectionOutcome::Failed { work } => {
                    let (used, failure) = problem.scored_failed(work.into_evidence());
                    RepairResult::RealizationFailed { used, failure }
                }
                ScoredSelectionOutcome::Selected {
                    selection,
                    scores,
                    work,
                } => {
                    let selected: Vec<VariableId> = selection.ids().collect();
                    let slots: Vec<usize> = selection.slots().collect();
                    let state = selection.current().state().clone();
                    let realized = match problem.scored_selected(
                        requested,
                        &selected,
                        scores,
                        work.into_evidence(),
                    ) {
                        ProducerPhase::Completed { output, used } => RealizedRepair {
                            facts: output,
                            used,
                        },
                        ProducerPhase::Failed { used, failure } => {
                            return RepairResult::RealizationFailed { used, failure };
                        }
                        ProducerPhase::Unavailable { cause } => {
                            return RepairResult::RealizationUnavailable { cause };
                        }
                    };
                    let construction_used = match problem
                        .min_conflicts_repair_construction(&realized.facts)
                    {
                        ProducerPhase::Completed { output: (), used } => used,
                        ProducerPhase::Failed { used, failure } => {
                            return RepairResult::RepairConstructionFailed {
                                realized,
                                used,
                                failure,
                            };
                        }
                        ProducerPhase::Unavailable { cause } => {
                            return RepairResult::RepairConstructionUnavailable { realized, cause };
                        }
                    };
                    let (next, probes) =
                        run_sequential_backend(problem, state, slots, rng, &mut workspace.repair);
                    if let Some(meter) = &self.meter {
                        meter.charge(probes);
                    }
                    let evidence = problem.candidate_evidence(&selected, &next);
                    let constructed = ConstructedRepair {
                        realized,
                        used: construction_used,
                    };
                    let backend_used =
                        match problem.min_conflicts_backend(&constructed.realized.facts, probes) {
                            ProducerPhase::Completed { output: (), used } => used,
                            ProducerPhase::Failed { used, failure } => {
                                return RepairResult::BackendFailed {
                                    constructed,
                                    used,
                                    failure,
                                };
                            }
                            ProducerPhase::Unavailable { cause } => {
                                return RepairResult::BackendUnavailable { constructed, cause };
                            }
                        };
                    let attempted = AttemptedRepair {
                        constructed,
                        evidence,
                        used: backend_used,
                    };
                    materialize(problem, current, next, attempted)
                }
            },
        )
    }
}
