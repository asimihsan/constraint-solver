// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, you can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

use deterministic_rng::{DeterministicRng, ReproducibleRng as _};

use crate::conflict::VariableId;
use crate::lns::{
    AttemptedRepair, ConstructedRepair, DestroyActionProblem, ProducerPhase, RealizedRepair,
    Repair, RepairContext, RepairResult, RepairSelection, SelectionContext,
};
use crate::variable_selection::{VariableSelectionDomain, with_selected_variables};

use super::{
    MinConflictsProblem, MinConflictsRepair, MinConflictsRepairBuffers, MinConflictsWorkspace,
    SelectFreed,
};

impl<P, S> Repair<P> for MinConflictsRepair<S>
where
    P: MinConflictsProblem + VariableSelectionDomain + DestroyActionProblem,
    S: SelectFreed<P>,
{
    type Workspace = MinConflictsWorkspace<S::Workspace, P::Value>;

    fn new_workspace(&self) -> Self::Workspace {
        MinConflictsWorkspace::new(self.selector.new_workspace())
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
        with_selected_variables(
            problem,
            current,
            &self.selector,
            destroy,
            &mut workspace.selection,
            rng,
            |selected, repair_rng| {
                let repaired: Vec<VariableId> = selected.ids().collect();
                let realized = match problem.min_conflicts_realization(requested, &repaired) {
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
                let construction_used =
                    match problem.min_conflicts_repair_construction(&realized.facts) {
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
                let (next, probes) = run_sequential_backend(
                    problem,
                    selected.current().state().clone(),
                    selected.slots(),
                    repair_rng,
                    &mut workspace.repair,
                );
                if let Some(meter) = &self.meter {
                    meter.charge(probes);
                }
                let evidence = problem.candidate_evidence(&repaired, &next);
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
            },
        )
    }
}

pub(super) fn select_matching_destroy_action<'menu, P>(
    context: SelectionContext<'menu, '_, P>,
) -> RepairSelection<'menu, P>
where
    P: MinConflictsProblem + DestroyActionProblem,
    P::ActionEvidence: 'menu,
{
    let SelectionContext {
        problem,
        destroy,
        mut actions,
        ..
    } = context;
    if actions.len() == 0 {
        return RepairSelection::Unavailable {
            cause: problem.min_conflicts_selection_unavailable(destroy),
        };
    }
    let mut inspected = 0_usize;
    for action in &mut actions {
        inspected = inspected.saturating_add(1);
        if problem.destroy_size(action.evidence()) == destroy {
            let used = problem.min_conflicts_selection_used(inspected, action.evidence());
            return RepairSelection::Selected { action, used };
        }
    }
    let (used, failure) = problem.min_conflicts_selection_failed(inspected, destroy);
    RepairSelection::Failed { used, failure }
}

pub(super) fn materialize<P: MinConflictsProblem>(
    problem: &P,
    current: &crate::EvaluatedState<P>,
    next: P::State,
    attempted: AttemptedRepair<P>,
) -> RepairResult<P> {
    match problem.min_conflicts_materialization(
        current,
        next,
        &attempted.constructed.realized.facts,
    ) {
        ProducerPhase::Completed { output, used } => RepairResult::Candidate {
            attempted,
            materialized: output,
            used,
        },
        ProducerPhase::Failed { used, failure } => RepairResult::MaterializationFailed {
            attempted,
            used,
            failure,
        },
        ProducerPhase::Unavailable { cause } => {
            RepairResult::MaterializationUnavailable { attempted, cause }
        }
    }
}

pub(super) fn run_sequential_backend<P: MinConflictsProblem>(
    problem: &P,
    mut state: P::State,
    slots: impl IntoIterator<Item = usize>,
    rng: &mut DeterministicRng,
    workspace: &mut MinConflictsRepairBuffers<P::Value>,
) -> (P::State, u64) {
    let mut probes = 0_u64;
    for slot in slots {
        probes = probes.saturating_add(reassign_min_conflicts(
            problem, &mut state, slot, rng, workspace,
        ));
    }
    (state, probes)
}

fn reassign_min_conflicts<P: MinConflictsProblem>(
    problem: &P,
    state: &mut [P::Value],
    slot: usize,
    rng: &mut DeterministicRng,
    workspace: &mut MinConflictsRepairBuffers<P::Value>,
) -> u64 {
    let Ok(id) = u32::try_from(slot) else {
        return 0;
    };
    let variable = VariableId(id);
    workspace.menu.clear();
    problem.candidates(state, variable, &mut workspace.menu);
    if workspace.menu.is_empty() {
        return 0;
    }
    let original = state[slot];
    let mut best_count = u32::MAX;
    let mut probes = 0_u64;
    for (position, value) in workspace.menu.iter().enumerate() {
        if workspace.menu[..position].contains(value) {
            continue;
        }
        state[slot] = *value;
        let count = problem.conflicts_incident_to(state, variable, &mut workspace.scope_values);
        probes = probes.saturating_add(1);
        if count < best_count {
            best_count = count;
            workspace.minima.clear();
        }
        if count == best_count {
            workspace.minima.push(*value);
        }
    }
    if let Some(chosen) = rng.choose_index(workspace.minima.len()) {
        state[slot] = workspace.minima[chosen];
    } else {
        state[slot] = original;
    }
    probes
}
