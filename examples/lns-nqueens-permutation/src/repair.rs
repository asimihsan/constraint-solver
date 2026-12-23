// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Permutation-preserving destroy and repair producer.

use constraint_solver_lns::{
    AttemptedRepair, ChangedValue, ConstructedRepair, CountedPrecondition, CountedWork,
    DestroyActionProblem as _, EvaluatedState, MaterializationFacts, OrderedValues, PhaseFailure,
    PhaseFailureCode, RandomK, RealizationFacts, RealizedRepair, RelationEdge, RelationEdges,
    Repair, RepairContext, RepairResult, RepairSelection, SelectFreed, SelectionContext,
    ShuffleRngExt as _, VariableSelectionWorkspace, with_selected_variables,
};

use crate::{PermutationNQueens, RepermuteCandidate};

/// The destroy/repair move: free columns and reshuffle exactly their rows.
#[derive(Clone, Debug, Default)]
pub struct RepermuteColumns<S = RandomK> {
    selector: S,
}

/// Reusable execution workspace for permutation-preserving repair.
#[derive(Debug)]
pub struct RepermuteWorkspace<S> {
    selection: VariableSelectionWorkspace<S>,
    freed_rows: Vec<u8>,
}

impl<S> RepermuteWorkspace<S> {
    fn new(selector: S) -> Self {
        Self {
            selection: VariableSelectionWorkspace::new(selector),
            freed_rows: Vec::new(),
        }
    }
}

impl<S: Default> Default for RepermuteWorkspace<S> {
    fn default() -> Self {
        Self::new(S::default())
    }
}

impl<S> RepermuteColumns<S> {
    /// Creates a permutation-preserving repair owning `selector`.
    #[must_use]
    pub const fn new(selector: S) -> Self {
        Self { selector }
    }
}

impl<S> Repair<PermutationNQueens> for RepermuteColumns<S>
where
    S: SelectFreed<PermutationNQueens>,
{
    type Workspace = RepermuteWorkspace<S::Workspace>;

    fn new_workspace(&self) -> Self::Workspace {
        RepermuteWorkspace::new(self.selector.new_workspace())
    }

    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, PermutationNQueens>,
        _workspace: &mut Self::Workspace,
    ) -> RepairSelection<'menu, PermutationNQueens>
    where
        constraint_solver_lns::DeclaredAction: 'menu,
    {
        let SelectionContext {
            problem,
            destroy,
            mut actions,
            ..
        } = context;
        if actions.len() == 0 {
            return RepairSelection::Unavailable {
                cause: CountedPrecondition(u64_count(destroy.get())),
            };
        }
        let mut inspected = 0_usize;
        for action in &mut actions {
            inspected = inspected.saturating_add(1);
            if problem.destroy_size(action.evidence()) == destroy {
                return RepairSelection::Selected {
                    action,
                    used: CountedWork(u64_count(inspected)),
                };
            }
        }
        RepairSelection::Failed {
            used: CountedWork(u64_count(inspected)),
            failure: PhaseFailure::new(
                PhaseFailureCode::ProducerRejected,
                u64_count(destroy.get()),
            ),
        }
    }

    fn repair(
        &self,
        context: RepairContext<'_, PermutationNQueens>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<PermutationNQueens> {
        let RepairContext {
            problem,
            current,
            destroy,
            requested,
            rng,
        } = context;
        with_selected_variables(
            problem,
            current,
            &self.selector,
            destroy,
            &mut workspace.selection,
            rng,
            |selected, repair_rng| {
                let variables: Vec<_> = selected.ids().collect();
                let used = CountedWork(u64_count(variables.len()));
                let realized_domain = match OrderedValues::try_new(variables.clone()) {
                    Ok(realized) => realized,
                    Err(_cause) => {
                        return RepairResult::RealizationFailed {
                            used,
                            failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
                        };
                    }
                };
                let requested_edges = requested
                    .iter()
                    .flat_map(|action| {
                        variables
                            .iter()
                            .copied()
                            .map(move |variable| RelationEdge::new(*action, variable))
                    })
                    .collect();
                let requested_to_realized =
                    match RelationEdges::try_new(requested_edges, requested, &realized_domain) {
                        Ok(relation) => relation,
                        Err(_cause) => {
                            return RepairResult::RealizationFailed {
                                used,
                                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
                            };
                        }
                    };
                let realized = RealizedRepair {
                    facts: RealizationFacts {
                        realized: realized_domain,
                        requested_to_realized,
                    },
                    used,
                };

                workspace.freed_rows.clear();
                for column in selected.slots() {
                    let Some(row) = selected.current().state().get(column).copied() else {
                        return RepairResult::RepairConstructionFailed {
                            realized,
                            used,
                            failure: PhaseFailure::new(
                                PhaseFailureCode::ProducerRejected,
                                u64_count(column),
                            ),
                        };
                    };
                    workspace.freed_rows.push(row);
                }
                let constructed = ConstructedRepair { realized, used };
                workspace.freed_rows.shuffle_with_rng(repair_rng);
                let mut next = selected.current().state().clone();
                for (column, row) in selected.slots().zip(workspace.freed_rows.iter().copied()) {
                    let Some(slot) = next.get_mut(column) else {
                        return RepairResult::BackendFailed {
                            constructed,
                            used,
                            failure: PhaseFailure::new(
                                PhaseFailureCode::BackendRejected,
                                u64_count(column),
                            ),
                        };
                    };
                    *slot = row;
                }
                let evidence = RepermuteCandidate {
                    assignments: variables
                        .iter()
                        .filter_map(|variable| {
                            variable
                                .slot_within(next.len())
                                .map(|slot| (*variable, next[slot]))
                        })
                        .collect(),
                };
                let attempted = AttemptedRepair {
                    constructed,
                    evidence,
                    used,
                };
                materialize(current, next, attempted, &variables)
            },
        )
    }
}

fn materialize(
    current: &EvaluatedState<PermutationNQueens>,
    state: Vec<u8>,
    attempted: AttemptedRepair<PermutationNQueens>,
    realized: &[constraint_solver_lns::VariableId],
) -> RepairResult<PermutationNQueens> {
    let used = CountedWork(u64_count(realized.len()));
    let mut changes = Vec::new();
    for &variable in realized {
        let Some(slot) = variable.slot_within(state.len()) else {
            return RepairResult::MaterializationFailed {
                attempted,
                used,
                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, u64::from(variable.0)),
            };
        };
        let before = current.state()[slot];
        let after = state[slot];
        if before == after {
            continue;
        }
        let Ok(change) = ChangedValue::try_new(variable, before, after) else {
            return RepairResult::MaterializationFailed {
                attempted,
                used,
                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, u64::from(variable.0)),
            };
        };
        changes.push(change);
    }
    let changed = match OrderedValues::try_new(changes) {
        Ok(changed) => changed,
        Err(_cause) => {
            return RepairResult::MaterializationFailed {
                attempted,
                used,
                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
            };
        }
    };
    let realized_domain = attempted.constructed.realized.facts.realized.clone();
    let edges = changed
        .iter()
        .cloned()
        .map(|change| {
            let variable = *change.decision();
            RelationEdge::new(change, variable)
        })
        .collect();
    let changed_to_realized = match RelationEdges::try_new(edges, &changed, &realized_domain) {
        Ok(relation) => relation,
        Err(_cause) => {
            return RepairResult::MaterializationFailed {
                attempted,
                used,
                failure: PhaseFailure::new(PhaseFailureCode::OutputRejected, 0),
            };
        }
    };
    RepairResult::Candidate {
        attempted,
        materialized: MaterializationFacts {
            state,
            changed,
            changed_to_realized,
        },
        used,
    }
}

fn u64_count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}
