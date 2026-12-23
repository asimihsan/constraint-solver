// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Rectangle-specific min-conflicts phase receipts.

use super::{Position, RectangleCandidate, RectangleLayout};
use constraint_solver_lns::{
    BackendUsed, ChangedValue, EvaluatedState, MaterializationFacts, MaterializationUsed,
    MinConflictsProblem, OrderedValues, ProducerPhase, RealizationFacts, RealizationUsed,
    RepairConstructionUsed, SelectionUsed, VariableId,
};

impl MinConflictsProblem for RectangleLayout {
    type Value = Position;

    fn candidates(&self, state: &[Position], variable: VariableId, menu: &mut Vec<Position>) {
        fn push_unique(candidate: Position, menu: &mut Vec<Position>) {
            if !menu.contains(&candidate) {
                menu.push(candidate);
            }
        }
        let Ok(slot) = usize::try_from(variable.0) else {
            return;
        };
        let (width, height) = self.sizes()[slot];
        push_unique(state[slot], menu);
        for (other, (x, y)) in state.iter().enumerate() {
            if other == slot {
                continue;
            }
            let (other_width, other_height) = self.sizes()[other];
            push_unique((*x + other_width + self.gap(), *y), menu);
            push_unique((*x - width - self.gap(), *y), menu);
            push_unique((*x, *y + other_height + self.gap()), menu);
            push_unique((*x, *y - height - self.gap()), menu);
        }
    }

    fn conflicts_incident_to(
        &self,
        state: &[Position],
        variable: VariableId,
        _scope_values: &mut Vec<Position>,
    ) -> u32 {
        let Ok(slot) = usize::try_from(variable.0) else {
            return 0;
        };
        u32::try_from(
            (0..state.len())
                .filter(|other| *other != slot && self.too_close(state, slot, *other))
                .count(),
        )
        .unwrap_or(u32::MAX)
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Position],
    ) -> Self::CandidateEvidence {
        RectangleCandidate {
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
        work(inspected)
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
            work(inspected),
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
        ProducerPhase::completed(facts, work(repaired.len()))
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
        ProducerPhase::completed((), work(realized.realized.len()))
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
            work(inspected),
        )
    }
}

trait SlotIndex {
    fn checked_into_slot(self, bound: usize) -> Option<usize>;
}

impl SlotIndex for usize {
    fn checked_into_slot(self, bound: usize) -> Option<usize> {
        (self < bound).then_some(self)
    }
}

type GraphPhase<Output> = ProducerPhase<
    Output,
    constraint_solver_lns::CountedWork,
    constraint_solver_lns::PhaseFailure,
    constraint_solver_lns::CountedPrecondition,
>;

fn work(value: usize) -> constraint_solver_lns::CountedWork {
    constraint_solver_lns::CountedWork(u64::try_from(value).unwrap_or(u64::MAX))
}

fn failure(
    code: constraint_solver_lns::PhaseFailureCode,
    operand: usize,
) -> constraint_solver_lns::PhaseFailure {
    constraint_solver_lns::PhaseFailure::new(code, u64::try_from(operand).unwrap_or(u64::MAX))
}

fn failed<Output>(used: usize, operand: usize) -> GraphPhase<Output> {
    ProducerPhase::Failed {
        used: work(used),
        failure: failure(
            constraint_solver_lns::PhaseFailureCode::ProducerRejected,
            operand,
        ),
    }
}
