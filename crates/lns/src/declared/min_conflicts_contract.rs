// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Explicit min-conflicts phase facts for declared CSPs.

use crate::conflict::VariableId;
use crate::lns::{DestroySize, MaterializationFacts, ProducerPhase, RealizationFacts};
use crate::min_conflicts::{
    AccountScoredRealization, MinConflictsBackend, MinConflictsMaterialization,
    MinConflictsProblem, MinConflictsRealization, MinConflictsRepairConstruction, ScoredEvidence,
    ScoredWorkUnits,
};
use crate::relation::{ChangedValue, OrderedValues, RelationEdge, RelationEdges};
use crate::variable_selection::{
    ScoreFreed, ScoredRealizationWork, ScoredResolverWork, VariableScoreRow,
};
use crate::work::{CountedPrecondition, CountedWork, PhaseFailure, PhaseFailureCode};

use super::{CspProblem, DeclaredAction, DeclaredCandidate};

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn rejected<Output>(
    code: PhaseFailureCode,
    used: usize,
    operand: usize,
) -> ProducerPhase<Output, CountedWork, PhaseFailure, CountedPrecondition> {
    ProducerPhase::Failed {
        used: CountedWork(count(used)),
        failure: PhaseFailure::new(code, count(operand)),
    }
}

impl<V: Copy + Eq, Q: Copy + Ord> MinConflictsProblem for CspProblem<V, Q> {
    type Value = V;

    fn candidates(&self, _state: &[V], variable: VariableId, menu: &mut Vec<V>) {
        menu.extend_from_slice(self.domain(variable));
    }

    fn conflicts_incident_to(
        &self,
        state: &[V],
        variable: VariableId,
        scope_values: &mut Vec<V>,
    ) -> u32 {
        self.slot(variable).map_or(0, |slot| {
            self.incident_violations(state, slot, scope_values)
        })
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence {
        DeclaredCandidate {
            assignments: repaired
                .iter()
                .filter_map(|variable| {
                    let slot = self.slot(*variable)?;
                    Some((*variable, *state.get(slot)?))
                })
                .collect(),
        }
    }

    fn min_conflicts_selection_used(
        &self,
        inspected: usize,
        _action: &Self::ActionEvidence,
    ) -> CountedWork {
        CountedWork(count(inspected))
    }

    fn min_conflicts_selection_unavailable(&self, destroy: DestroySize) -> CountedPrecondition {
        CountedPrecondition(count(destroy.get()))
    }

    fn min_conflicts_selection_failed(
        &self,
        inspected: usize,
        destroy: DestroySize,
    ) -> (CountedWork, PhaseFailure) {
        (
            CountedWork(count(inspected)),
            PhaseFailure::new(PhaseFailureCode::ProducerRejected, count(destroy.get())),
        )
    }

    fn min_conflicts_realization(
        &self,
        requested: &OrderedValues<DeclaredAction>,
        repaired: &[VariableId],
    ) -> MinConflictsRealization<Self> {
        let Some(action) = requested.get(0).copied().filter(|_| requested.len() == 1) else {
            return rejected(PhaseFailureCode::ProducerRejected, 0, requested.len());
        };
        if repaired.is_empty() {
            return rejected(PhaseFailureCode::ProducerRejected, 0, action.destroy.get());
        }
        let Ok(realized) = OrderedValues::try_new(repaired.to_vec()) else {
            return rejected(
                PhaseFailureCode::ProducerRejected,
                repaired.len(),
                repaired.len(),
            );
        };
        let edges = repaired
            .iter()
            .copied()
            .map(|variable| RelationEdge::new(action, variable))
            .collect();
        let Ok(requested_to_realized) = RelationEdges::try_new(edges, requested, &realized) else {
            return rejected(
                PhaseFailureCode::ProducerRejected,
                repaired.len(),
                repaired.len(),
            );
        };
        ProducerPhase::Completed {
            output: RealizationFacts {
                realized,
                requested_to_realized,
            },
            used: CountedWork(count(repaired.len())),
        }
    }

    fn min_conflicts_repair_construction(
        &self,
        realized: &RealizationFacts<Self>,
    ) -> MinConflictsRepairConstruction<Self> {
        ProducerPhase::Completed {
            output: (),
            used: CountedWork(count(realized.realized.len())),
        }
    }

    fn min_conflicts_backend(
        &self,
        _realized: &RealizationFacts<Self>,
        probes: u64,
    ) -> MinConflictsBackend<Self> {
        ProducerPhase::Completed {
            output: (),
            used: CountedWork(probes),
        }
    }

    fn min_conflicts_materialization(
        &self,
        current: &crate::EvaluatedState<Self>,
        state: Self::State,
        realized: &RealizationFacts<Self>,
    ) -> MinConflictsMaterialization<Self> {
        let inspected = realized.realized.len();
        let mut changes = Vec::new();
        for decision in &realized.realized {
            let Some(slot) = self.slot(*decision) else {
                return rejected(PhaseFailureCode::OutputRejected, inspected, inspected);
            };
            let (Some(before), Some(after)) = (current.state().get(slot), state.get(slot)) else {
                return rejected(PhaseFailureCode::OutputRejected, inspected, slot);
            };
            if before != after {
                let Ok(change) = ChangedValue::try_new(*decision, *before, *after) else {
                    return rejected(PhaseFailureCode::OutputRejected, inspected, slot);
                };
                changes.push(change);
            }
        }
        let Ok(changed) = OrderedValues::try_new(changes) else {
            return rejected(PhaseFailureCode::OutputRejected, inspected, inspected);
        };
        let edges = changed
            .iter()
            .map(|change| RelationEdge::new(change.clone(), *change.decision()))
            .collect();
        let Ok(changed_to_realized) = RelationEdges::try_new(edges, &changed, &realized.realized)
        else {
            return rejected(PhaseFailureCode::OutputRejected, inspected, inspected);
        };
        ProducerPhase::Completed {
            output: MaterializationFacts {
                state,
                changed,
                changed_to_realized,
            },
            used: CountedWork(count(inspected)),
        }
    }
}

fn scored_units<Projection: ScoredWorkUnits, Scorer: ScoredWorkUnits>(
    work: &ScoredRealizationWork<Projection, Scorer, ScoredResolverWork>,
) -> u64 {
    work.projection
        .scored_work_units()
        .saturating_add(work.scorer.scored_work_units())
        .saturating_add(u64::try_from(work.resolver.inspected_rows).unwrap_or(u64::MAX))
        .saturating_add(u64::try_from(work.resolver.ranked_rows).unwrap_or(u64::MAX))
        .saturating_add(u64::try_from(work.resolver.selected_variables).unwrap_or(u64::MAX))
}

impl<V, Q, S> AccountScoredRealization<S> for CspProblem<V, Q>
where
    V: Copy + Eq,
    Q: Copy + Ord,
    S: ScoreFreed<Self>,
    S::ProjectionWork: ScoredWorkUnits,
    S::ScorerWork: ScoredWorkUnits,
{
    fn scored_selected(
        &self,
        requested: &OrderedValues<DeclaredAction>,
        selected: &[VariableId],
        _scores: &[VariableScoreRow],
        evidence: ScoredEvidence<Self, S>,
    ) -> MinConflictsRealization<Self> {
        let selection_units = scored_units(evidence.work());
        match self.min_conflicts_realization(requested, selected) {
            ProducerPhase::Completed { output, used } => ProducerPhase::Completed {
                output,
                used: CountedWork(used.0.saturating_add(selection_units)),
            },
            ProducerPhase::Failed { used, failure } => ProducerPhase::Failed {
                used: CountedWork(used.0.saturating_add(selection_units)),
                failure,
            },
            ProducerPhase::Unavailable { cause } => ProducerPhase::Unavailable { cause },
        }
    }

    fn scored_abstained(&self, evidence: ScoredEvidence<Self, S>) -> CountedWork {
        CountedWork(scored_units(evidence.work()))
    }

    fn scored_failed(&self, evidence: ScoredEvidence<Self, S>) -> (CountedWork, PhaseFailure) {
        let used = scored_units(evidence.work());
        (
            CountedWork(used),
            PhaseFailure::new(PhaseFailureCode::ProducerRejected, used),
        )
    }

    fn scored_domain_too_small(&self, cause: crate::LegalDomainTooSmall) -> CountedPrecondition {
        CountedPrecondition(u64::try_from(cause.requested).unwrap_or(u64::MAX))
    }
}
