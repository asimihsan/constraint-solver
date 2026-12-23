// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Seven-phase min-conflicts accounting for the rectangle fixture.

use constraint_solver_lns::{
    ChangedValue, CountedWork, EvaluatedState, MaterializationFacts, MinConflictsProblem,
    OrderedValues, ProducerPhase, RealizationFacts, SelectionUsed, VariableId,
};

use super::{ClusteredRectangles, Position, RectangleFixtureCandidate};

impl MinConflictsProblem for ClusteredRectangles {
    type Value = Position;

    fn candidates(&self, _state: &[Position], variable: VariableId, menu: &mut Vec<Position>) {
        if let Some(slot) = variable.slot_within(self.domains.len()) {
            menu.extend_from_slice(&self.domains[slot]);
        }
    }

    fn conflicts_incident_to(
        &self,
        state: &[Position],
        variable: VariableId,
        _scope_values: &mut Vec<Position>,
    ) -> u32 {
        let Some(slot) = variable.slot_within(self.domains.len()) else {
            return 0;
        };
        let incident = self
            .hard_pairs
            .iter()
            .filter(|(first, second)| {
                (*first == slot || *second == slot) && self.too_close(state[*first], state[*second])
            })
            .count();
        u32::try_from(incident).expect("fixture incidence fits u32")
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Position],
    ) -> Self::CandidateEvidence {
        RectangleFixtureCandidate {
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
        CountedWork(u64::try_from(inspected).unwrap_or(u64::MAX))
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
            CountedWork(u64::try_from(inspected).unwrap_or(u64::MAX)),
            failure(
                constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                destroy.get(),
            ),
        )
    }

    fn min_conflicts_realization(
        &self,
        requested: &OrderedValues<Self::RequestAtom>,
        repaired: &[VariableId],
    ) -> constraint_solver_lns::min_conflicts::MinConflictsRealization<Self> {
        let Some(action) = requested.get(0).copied().filter(|_| requested.len() == 1) else {
            return failed(0, requested.len());
        };
        if repaired.is_empty() {
            return failed(0, action);
        }
        let values: Vec<usize> = repaired
            .iter()
            .filter_map(|variable| usize::try_from(variable.0).ok())
            .collect();
        let Ok(realized) = OrderedValues::try_new(values.clone()) else {
            return failed(repaired.len(), repaired.len());
        };
        let edges = values
            .iter()
            .copied()
            .map(|variable| constraint_solver_lns::RelationEdge::new(action, variable))
            .collect();
        let Ok(requested_to_realized) =
            constraint_solver_lns::RelationEdges::try_new(edges, requested, &realized)
        else {
            return failed(repaired.len(), repaired.len());
        };
        ProducerPhase::Completed {
            output: RealizationFacts {
                realized,
                requested_to_realized,
            },
            used: CountedWork(u64::try_from(repaired.len()).unwrap_or(u64::MAX)),
        }
    }

    fn min_conflicts_repair_construction(
        &self,
        realized: &RealizationFacts<Self>,
    ) -> constraint_solver_lns::min_conflicts::MinConflictsRepairConstruction<Self> {
        ProducerPhase::Completed {
            output: (),
            used: CountedWork(u64::try_from(realized.realized.len()).unwrap_or(u64::MAX)),
        }
    }

    fn min_conflicts_backend(
        &self,
        _realized: &RealizationFacts<Self>,
        probes: u64,
    ) -> constraint_solver_lns::min_conflicts::MinConflictsBackend<Self> {
        ProducerPhase::Completed {
            output: (),
            used: CountedWork(probes),
        }
    }

    fn min_conflicts_materialization(
        &self,
        current: &EvaluatedState<Self>,
        state: Vec<Position>,
        realized: &RealizationFacts<Self>,
    ) -> constraint_solver_lns::min_conflicts::MinConflictsMaterialization<Self> {
        let inspected = realized.realized.len();
        let mut changes = Vec::new();
        for decision in &realized.realized {
            let Some(slot) = (*decision).checked_into_slot(current.state().len()) else {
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
        let Ok(changed) = OrderedValues::try_new(changes) else {
            return failed(inspected, inspected);
        };
        let edges = changed
            .iter()
            .map(|change| {
                constraint_solver_lns::RelationEdge::new(change.clone(), *change.decision())
            })
            .collect();
        let Ok(changed_to_realized) =
            constraint_solver_lns::RelationEdges::try_new(edges, &changed, &realized.realized)
        else {
            return failed(inspected, inspected);
        };
        ProducerPhase::Completed {
            output: MaterializationFacts {
                state,
                changed,
                changed_to_realized,
            },
            used: CountedWork(u64::try_from(inspected).unwrap_or(u64::MAX)),
        }
    }
}

type GraphPhase<Output> = ProducerPhase<
    Output,
    constraint_solver_lns::CountedWork,
    constraint_solver_lns::PhaseFailure,
    constraint_solver_lns::CountedPrecondition,
>;
fn failure(
    code: constraint_solver_lns::PhaseFailureCode,
    operand: usize,
) -> constraint_solver_lns::PhaseFailure {
    constraint_solver_lns::PhaseFailure::new(code, u64::try_from(operand).unwrap_or(u64::MAX))
}
fn failed<Output>(used: usize, operand: usize) -> GraphPhase<Output> {
    ProducerPhase::Failed {
        used: CountedWork(u64::try_from(used).unwrap_or(u64::MAX)),
        failure: failure(
            constraint_solver_lns::PhaseFailureCode::ProducerRejected,
            operand,
        ),
    }
}
trait Slots {
    fn checked_into_slot(self, bound: usize) -> Option<usize>;
}
impl Slots for usize {
    fn checked_into_slot(self, bound: usize) -> Option<usize> {
        (self < bound).then_some(self)
    }
}
