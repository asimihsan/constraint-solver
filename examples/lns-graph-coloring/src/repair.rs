// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Graph-colouring min-conflicts menus, probes, and phase receipts.

use super::{GraphColouring, GraphColouringCandidate};
use constraint_solver_lns::{
    BackendUsed, ChangedValue, EvaluatedState, MaterializationFacts, MaterializationUsed,
    MinConflictsProblem, OrderedValues, ProducerPhase, RealizationFacts, RealizationUsed,
    RepairConstructionUsed, SelectionUsed, VariableId,
};

impl MinConflictsProblem for GraphColouring {
    type Value = super::Colour;

    fn candidates(
        &self,
        _state: &[super::Colour],
        _variable: VariableId,
        menu: &mut Vec<super::Colour>,
    ) {
        menu.extend(0..self.colours());
    }

    fn conflicts_incident_to(
        &self,
        state: &[super::Colour],
        variable: VariableId,
        _scope_values: &mut Vec<super::Colour>,
    ) -> u32 {
        let Ok(slot) = usize::try_from(variable.0) else {
            return 0;
        };
        let mine = state[slot];
        let incident = self
            .graph()
            .neighbours(slot)
            .iter()
            .filter(|neighbour| state[**neighbour] == mine)
            .count();
        u32::try_from(incident).expect("a vertex's degree fits in u32")
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence {
        GraphColouringCandidate {
            assignments: repaired
                .iter()
                .filter_map(|variable| {
                    variable
                        .slot_within(state.len())
                        .map(|slot| (*variable, state[slot]))
                })
                .collect(),
        }
    }

    fn min_conflicts_selection_used(
        &self,
        inspected: usize,
        _action: &Self::ActionEvidence,
    ) -> SelectionUsed<Self> {
        constraint_solver_lns::CountedWork(u64::try_from(inspected).unwrap_or(u64::MAX))
    }

    fn min_conflicts_selection_unavailable(
        &self,
        destroy: constraint_solver_lns::DestroySize,
    ) -> constraint_solver_lns::CountedPrecondition {
        constraint_solver_lns::CountedPrecondition(u64::try_from(destroy.get()).unwrap_or(u64::MAX))
    }

    fn min_conflicts_selection_failed(
        &self,
        inspected: usize,
        destroy: constraint_solver_lns::DestroySize,
    ) -> (SelectionUsed<Self>, constraint_solver_lns::PhaseFailure) {
        (
            constraint_solver_lns::CountedWork(u64::try_from(inspected).unwrap_or(u64::MAX)),
            constraint_solver_lns::PhaseFailure::new(
                constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                u64::try_from(destroy.get()).unwrap_or(u64::MAX),
            ),
        )
    }

    fn min_conflicts_realization(
        &self,
        requested: &OrderedValues<Self::RequestAtom>,
        repaired: &[VariableId],
    ) -> ProducerPhase<
        RealizationFacts<Self>,
        RealizationUsed<Self>,
        constraint_solver_lns::PhaseFailure,
        constraint_solver_lns::CountedPrecondition,
    > {
        let Some(action) = requested.get(0).copied().filter(|_| requested.len() == 1) else {
            return failed(0, requested.len());
        };
        if repaired.is_empty() {
            return failed(0, action);
        }
        let realized_values: Vec<usize> = repaired
            .iter()
            .filter_map(|variable| usize::try_from(variable.0).ok())
            .collect();
        let Ok(realized) = OrderedValues::try_new(realized_values) else {
            return failed(repaired.len(), repaired.len());
        };
        let Ok(facts) =
            constraint_solver_lns::bind_complete_realization::<Self>(requested, realized)
        else {
            return failed(repaired.len(), repaired.len());
        };
        ProducerPhase::completed(
            facts,
            constraint_solver_lns::CountedWork(u64::try_from(repaired.len()).unwrap_or(u64::MAX)),
        )
    }

    fn min_conflicts_repair_construction(
        &self,
        realized: &RealizationFacts<Self>,
    ) -> ProducerPhase<
        (),
        RepairConstructionUsed<Self>,
        constraint_solver_lns::PhaseFailure,
        constraint_solver_lns::CountedPrecondition,
    > {
        ProducerPhase::completed(
            (),
            constraint_solver_lns::CountedWork(
                u64::try_from(realized.realized.len()).unwrap_or(u64::MAX),
            ),
        )
    }

    fn min_conflicts_backend(
        &self,
        _realized: &RealizationFacts<Self>,
        probes: u64,
    ) -> ProducerPhase<
        (),
        BackendUsed<Self>,
        constraint_solver_lns::PhaseFailure,
        constraint_solver_lns::CountedPrecondition,
    > {
        ProducerPhase::completed((), constraint_solver_lns::CountedWork(probes))
    }

    fn min_conflicts_materialization(
        &self,
        current: &EvaluatedState<Self>,
        state: Self::State,
        realized: &RealizationFacts<Self>,
    ) -> ProducerPhase<
        MaterializationFacts<Self>,
        MaterializationUsed<Self>,
        constraint_solver_lns::PhaseFailure,
        constraint_solver_lns::CountedPrecondition,
    > {
        let inspected = realized.realized.len();
        let mut changes = Vec::new();
        for decision in &realized.realized {
            let Some(slot) = VariableId(u32::try_from(*decision).unwrap_or(u32::MAX))
                .slot_within(current.state().len())
            else {
                return failed(inspected, *decision);
            };
            let (Some(before), Some(after)) = (current.state().get(slot), state.get(slot)) else {
                return failed(inspected, slot);
            };
            if before != after {
                let Ok(change) = ChangedValue::try_new(*decision, *before, *after) else {
                    return failed(inspected, slot);
                };
                changes.push(change);
            }
        }
        let Ok(ordered_changes) = OrderedValues::try_new(changes) else {
            return failed(inspected, inspected);
        };
        let Ok((changed, changed_to_realized)) =
            constraint_solver_lns::relate_changes(ordered_changes, &realized.realized, |change| {
                *change.decision()
            })
        else {
            return failed(inspected, inspected);
        };
        ProducerPhase::completed(
            MaterializationFacts {
                state,
                changed,
                changed_to_realized,
            },
            constraint_solver_lns::CountedWork(u64::try_from(inspected).unwrap_or(u64::MAX)),
        )
    }
}

type GraphPhase<Output> = ProducerPhase<
    Output,
    constraint_solver_lns::CountedWork,
    constraint_solver_lns::PhaseFailure,
    constraint_solver_lns::CountedPrecondition,
>;

fn failed<Output>(used: usize, operand: usize) -> GraphPhase<Output> {
    ProducerPhase::failed(
        constraint_solver_lns::CountedWork(u64::try_from(used).unwrap_or(u64::MAX)),
        constraint_solver_lns::PhaseFailure::new(
            constraint_solver_lns::PhaseFailureCode::ProducerRejected,
            u64::try_from(operand).unwrap_or(u64::MAX),
        ),
    )
}
