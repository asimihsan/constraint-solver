// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Explicit min-conflicts phase hooks in the frozen public surface.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct FrozenConflictAction {
    destroy: DestroySize,
}

pub(super) struct FrozenConflictProblem;
pub(super) type FrozenRelatedProblem = FrozenConflictProblem;

impl FrozenConflictProblem {
    fn evaluate(state: &[u8]) -> ConflictEvaluation<NoQuality> {
        let conflicts = state
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| matches!(pair, [left, right] if left == right))
            .map(|(slot, _)| {
                let id = u32::try_from(slot).expect("surface fixtures are small");
                Conflict::new(vec![VariableId(id), VariableId(id + 1)])
            })
            .collect();
        let vocabulary = u32::try_from(state.len()).expect("surface fixtures are small");
        ConflictEvaluation::new(ConflictSet::new(vocabulary, conflicts), NoQuality)
    }
}

impl Problem for FrozenConflictProblem {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = ();
    type StateKey = Vec<u8>;
    type Menu = Vec<FrozenConflictAction>;
    type ActionEvidence = FrozenConflictAction;
    type CandidateEvidence = Vec<(VariableId, u8)>;
    type RequestAtom = usize;
    type RealizedAtom = usize;
    type DecisionAtom = usize;
    type DecisionValue = u8;
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &()
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, state: &EvaluatedState<Self>) -> Self::Menu {
        (1..=state.state().len())
            .filter_map(NonZeroUsize::new)
            .map(|destroy| FrozenConflictAction {
                destroy: DestroySize::new(destroy),
            })
            .collect()
    }

    fn requested_scope(&self, action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(action.destroy.get())
    }

    fn evaluate_with_work(
        &self,
        state: &Self::State,
        _context: EvaluationContext,
    ) -> (Self::Evaluation, CountedWork) {
        (
            Self::evaluate(state),
            CountedWork(u64::try_from(state.len().saturating_sub(1)).unwrap_or(u64::MAX)),
        )
    }

    fn validate_candidate_submission(
        &self,
        current: &EvaluatedState<Self>,
        facts: &CandidateFacts<Self>,
        state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        let mut reconstructed = current.state().clone();
        for (variable, value) in facts.attempted().candidate() {
            let Some(slot) = variable.slot_within(reconstructed.len()) else {
                return Err(validation_error(reconstructed.len()));
            };
            reconstructed[slot] = *value;
        }
        (reconstructed == *state)
            .then_some(())
            .ok_or_else(|| validation_error(state.len()))
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        if candidate.evaluation().score() == Self::evaluate(candidate.state()).score() {
            PhaseExecution::completed((), CountedWork(1))
        } else {
            PhaseExecution::failed(CountedWork(1), phase_failure(candidate.state().len()))
        }
    }
}

fn validation_error(operand: usize) -> CandidateValidationError<FrozenConflictProblem> {
    CandidateValidationErrorData::Realization(phase_failure(operand))
}

fn phase_failure(operand: usize) -> PhaseFailure {
    PhaseFailure::new(
        PhaseFailureCode::ProducerRejected,
        u64::try_from(operand).unwrap_or(u64::MAX),
    )
}

impl MinConflictsProblem for FrozenConflictProblem {
    type Value = u8;

    fn candidates(&self, _state: &[u8], _variable: VariableId, menu: &mut Vec<u8>) {
        menu.extend(0..3);
    }

    fn conflicts_incident_to(
        &self,
        _state: &[u8],
        _variable: VariableId,
        _scope_values: &mut Vec<u8>,
    ) -> u32 {
        0
    }

    fn candidate_evidence(
        &self,
        repaired: &[VariableId],
        state: &[Self::Value],
    ) -> Self::CandidateEvidence {
        repaired
            .iter()
            .filter_map(|variable| {
                variable
                    .slot_within(state.len())
                    .map(|slot| (*variable, state[slot]))
            })
            .collect()
    }

    fn min_conflicts_selection_used(
        &self,
        inspected: usize,
        _action: &Self::ActionEvidence,
    ) -> SelectionUsed<Self> {
        counted(inspected)
    }

    fn min_conflicts_selection_unavailable(&self, destroy: DestroySize) -> CountedPrecondition {
        CountedPrecondition(u64::try_from(destroy.get()).unwrap_or(u64::MAX))
    }

    fn min_conflicts_selection_failed(
        &self,
        inspected: usize,
        destroy: DestroySize,
    ) -> (SelectionUsed<Self>, PhaseFailure) {
        (counted(inspected), phase_failure(destroy.get()))
    }

    fn min_conflicts_realization(
        &self,
        requested: &OrderedValues<Self::RequestAtom>,
        repaired: &[VariableId],
    ) -> MinConflictsRealization<Self> {
        let Some(request) = requested.get(0).copied().filter(|_| requested.len() == 1) else {
            return failed(requested.len(), requested.len());
        };
        let slots: Vec<usize> = repaired
            .iter()
            .filter_map(|variable| usize::try_from(variable.0).ok())
            .collect();
        let Ok(realized) = OrderedValues::try_new(slots.clone()) else {
            return failed(repaired.len(), repaired.len());
        };
        let edges = slots
            .into_iter()
            .map(|slot| RelationEdge::new(request, slot))
            .collect();
        let Ok(requested_to_realized) = RelationEdges::try_new(edges, requested, &realized) else {
            return failed(repaired.len(), request);
        };
        ProducerPhase::Completed {
            output: RealizationFacts {
                realized,
                requested_to_realized,
            },
            used: counted(repaired.len()),
        }
    }

    fn min_conflicts_repair_construction(
        &self,
        realized: &RealizationFacts<Self>,
    ) -> MinConflictsRepairConstruction<Self> {
        ProducerPhase::Completed {
            output: (),
            used: counted(realized.realized.len()),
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
        current: &EvaluatedState<Self>,
        state: Self::State,
        realized: &RealizationFacts<Self>,
    ) -> MinConflictsMaterialization<Self> {
        let mut changes = Vec::new();
        for decision in &realized.realized {
            let (Some(before), Some(after)) =
                (current.state().get(*decision), state.get(*decision))
            else {
                return failed(realized.realized.len(), *decision);
            };
            if before != after {
                let Ok(change) = ChangedValue::try_new(*decision, *before, *after) else {
                    return failed(realized.realized.len(), *decision);
                };
                changes.push(change);
            }
        }
        let Ok(changed) = OrderedValues::try_new(changes) else {
            return failed(realized.realized.len(), realized.realized.len());
        };
        let edges = changed
            .iter()
            .map(|change| RelationEdge::new(change.clone(), *change.decision()))
            .collect();
        let Ok(changed_to_realized) = RelationEdges::try_new(edges, &changed, &realized.realized)
        else {
            return failed(realized.realized.len(), realized.realized.len());
        };
        ProducerPhase::Completed {
            output: MaterializationFacts {
                state,
                changed,
                changed_to_realized,
            },
            used: counted(realized.realized.len()),
        }
    }
}

type FrozenPhase<Output> = ProducerPhase<Output, CountedWork, PhaseFailure, CountedPrecondition>;

fn failed<Output>(used: usize, operand: usize) -> FrozenPhase<Output> {
    ProducerPhase::Failed {
        used: counted(used),
        failure: phase_failure(operand),
    }
}

fn counted(amount: usize) -> CountedWork {
    CountedWork(u64::try_from(amount).unwrap_or(u64::MAX))
}

impl RelatedVariables for FrozenConflictProblem {
    fn related(&self, _variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        out.push((VariableId(1), 2));
    }
}

pub(super) struct FrozenSelector;

impl SelectFreed<FrozenConflictProblem> for FrozenSelector {
    type Workspace = ();

    fn select(
        &self,
        _problem: &FrozenConflictProblem,
        current: &EvaluatedState<FrozenConflictProblem>,
        _legal: LegalVariables<'_>,
        _destroy: DestroySize,
        _rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        if !current.state().is_empty() {
            selected.push(VariableId(0));
        }
    }
}
