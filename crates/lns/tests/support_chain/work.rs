// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Exact seven-phase work and relation facts shared by chain fixtures.

use constraint_solver_lns::{
    CandidateValidationError, CandidateValidationErrorData, EvaluatedState, PhaseFailure,
    PhaseFailureCode, Problem,
};

use super::ChainCandidate;

pub(crate) fn validate_submission<P>(
    current: &EvaluatedState<P>,
    candidate: &ChainCandidate,
    state: &[u8],
) -> Result<(), CandidateValidationError<P>>
where
    P: Problem<
            State = Vec<u8>,
            CandidateEvidence = ChainCandidate,
            RealizationValidationError = PhaseFailure,
        >,
{
    let mut reconstructed = current.state().clone();
    for (variable, value) in &candidate.assignments {
        let Ok(index) = usize::try_from(variable.0) else {
            return invalid::<P>(variable.0);
        };
        let Some(slot) = reconstructed.get_mut(index) else {
            return invalid::<P>(variable.0);
        };
        *slot = *value;
    }
    if reconstructed == state {
        Ok(())
    } else {
        invalid::<P>(u32::try_from(candidate.assignments.len()).unwrap_or(u32::MAX))
    }
}

fn invalid<P: Problem<RealizationValidationError = PhaseFailure>>(
    operand: u32,
) -> Result<(), CandidateValidationError<P>> {
    Err(CandidateValidationErrorData::Realization(
        PhaseFailure::new(PhaseFailureCode::OutputRejected, u64::from(operand)),
    ))
}

macro_rules! chain_min_conflicts_work {
    () => {
        fn min_conflicts_selection_used(
            &self,
            inspected: usize,
            _action: &Self::ActionEvidence,
        ) -> constraint_solver_lns::SelectionUsed<Self> {
            constraint_solver_lns::CountedWork(u64::try_from(inspected).unwrap_or(u64::MAX))
        }

        fn min_conflicts_selection_unavailable(
            &self,
            destroy: constraint_solver_lns::DestroySize,
        ) -> constraint_solver_lns::CountedPrecondition {
            constraint_solver_lns::CountedPrecondition(
                u64::try_from(destroy.get()).unwrap_or(u64::MAX),
            )
        }

        fn min_conflicts_selection_failed(
            &self,
            inspected: usize,
            destroy: constraint_solver_lns::DestroySize,
        ) -> (
            constraint_solver_lns::SelectionUsed<Self>,
            constraint_solver_lns::PhaseFailure,
        ) {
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
            requested: &constraint_solver_lns::OrderedValues<Self::RequestAtom>,
            repaired: &[constraint_solver_lns::VariableId],
        ) -> constraint_solver_lns::min_conflicts::MinConflictsRealization<Self> {
            let Some(action) = requested.get(0).copied().filter(|_| requested.len() == 1) else {
                return constraint_solver_lns::ProducerPhase::Failed {
                    used: constraint_solver_lns::CountedWork(0),
                    failure: constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        u64::try_from(requested.len()).unwrap_or(u64::MAX),
                    ),
                };
            };
            let Ok(realized) = constraint_solver_lns::OrderedValues::try_new(repaired.to_vec())
            else {
                return constraint_solver_lns::ProducerPhase::Failed {
                    used: constraint_solver_lns::CountedWork(
                        u64::try_from(repaired.len()).unwrap_or(u64::MAX),
                    ),
                    failure: constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        u64::try_from(repaired.len()).unwrap_or(u64::MAX),
                    ),
                };
            };
            let edges = repaired
                .iter()
                .copied()
                .map(|variable| constraint_solver_lns::RelationEdge::new(action, variable))
                .collect();
            let Ok(requested_to_realized) =
                constraint_solver_lns::RelationEdges::try_new(edges, requested, &realized)
            else {
                return constraint_solver_lns::ProducerPhase::Failed {
                    used: constraint_solver_lns::CountedWork(
                        u64::try_from(repaired.len()).unwrap_or(u64::MAX),
                    ),
                    failure: constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::ProducerRejected,
                        u64::try_from(repaired.len()).unwrap_or(u64::MAX),
                    ),
                };
            };
            constraint_solver_lns::ProducerPhase::Completed {
                output: constraint_solver_lns::RealizationFacts {
                    realized,
                    requested_to_realized,
                },
                used: constraint_solver_lns::CountedWork(
                    u64::try_from(repaired.len()).unwrap_or(u64::MAX),
                ),
            }
        }

        fn min_conflicts_repair_construction(
            &self,
            realized: &constraint_solver_lns::RealizationFacts<Self>,
        ) -> constraint_solver_lns::min_conflicts::MinConflictsRepairConstruction<Self> {
            constraint_solver_lns::ProducerPhase::Completed {
                output: (),
                used: constraint_solver_lns::CountedWork(
                    u64::try_from(realized.realized.len()).unwrap_or(u64::MAX),
                ),
            }
        }

        fn min_conflicts_backend(
            &self,
            _realized: &constraint_solver_lns::RealizationFacts<Self>,
            probes: u64,
        ) -> constraint_solver_lns::min_conflicts::MinConflictsBackend<Self> {
            constraint_solver_lns::ProducerPhase::Completed {
                output: (),
                used: constraint_solver_lns::CountedWork(probes),
            }
        }

        fn min_conflicts_materialization(
            &self,
            current: &constraint_solver_lns::EvaluatedState<Self>,
            state: Self::State,
            realized: &constraint_solver_lns::RealizationFacts<Self>,
        ) -> constraint_solver_lns::min_conflicts::MinConflictsMaterialization<Self> {
            let used = constraint_solver_lns::CountedWork(
                u64::try_from(realized.realized.len()).unwrap_or(u64::MAX),
            );
            let changes: Vec<_> = realized
                .realized
                .iter()
                .filter_map(|variable| {
                    let slot = usize::try_from(variable.0).ok()?;
                    let before = *current.state().get(slot)?;
                    let after = *state.get(slot)?;
                    (before != after)
                        .then(|| {
                            constraint_solver_lns::ChangedValue::try_new(*variable, before, after)
                                .ok()
                        })
                        .flatten()
                })
                .collect();
            let Ok(changed) = constraint_solver_lns::OrderedValues::try_new(changes) else {
                return constraint_solver_lns::ProducerPhase::Failed {
                    used,
                    failure: constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::OutputRejected,
                        used.0,
                    ),
                };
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
                return constraint_solver_lns::ProducerPhase::Failed {
                    used,
                    failure: constraint_solver_lns::PhaseFailure::new(
                        constraint_solver_lns::PhaseFailureCode::OutputRejected,
                        used.0,
                    ),
                };
            };
            constraint_solver_lns::ProducerPhase::Completed {
                output: constraint_solver_lns::MaterializationFacts {
                    state,
                    changed,
                    changed_to_realized,
                },
                used,
            }
        }
    };
}

pub(crate) use chain_min_conflicts_work;
