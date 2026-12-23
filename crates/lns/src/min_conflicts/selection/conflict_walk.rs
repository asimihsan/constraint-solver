// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Connected-frontier selection over the current violated-conflict graph.

use deterministic_rng::{DeterministicRng, ReproducibleRng as _};

use crate::conflict::{ConflictEvaluation, ConflictSet, VariableId};
use crate::lns::DestroySize;
use crate::search::{EvaluatedState, Problem};
use crate::variable_selection::LegalVariables;

use super::SelectFreed;

/// Walks one connected component of the current violated-conflict clique graph.
///
/// The seed is uniform over currently conflicted variables. Each later variable
/// is uniform over the ascending, deduplicated union of unselected neighbours of
/// the whole selected suffix. The walk stops underfilled when that frontier is
/// empty and never scatter-fills from another component.
///
/// Every variable reachable through this graph is already conflicted, so this
/// policy's support is a subset of [`crate::ConflictedK`]. It cannot free the
/// unconflicted neighbour required by the measured clamp. This is a
/// reverse-PGLNS-style measured control with a different closeness relation; it
/// is not propagation-guided LNS because this kernel has no propagator or trail.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ConflictWalk;

/// Reusable buffers for [`ConflictWalk`].
#[derive(Debug, Default)]
pub struct ConflictWalkWorkspace {
    seed_pool: Vec<VariableId>,
    incident: Vec<Vec<usize>>,
    selected: Vec<bool>,
    frontier: Vec<bool>,
    expanded_conflicts: Vec<bool>,
    frontier_pool: Vec<usize>,
}

impl<P, V> SelectFreed<P> for ConflictWalk
where
    P: Problem<State = Vec<V>, Evaluation = ConflictEvaluation<<P as Problem>::Quality>>,
{
    type Workspace = ConflictWalkWorkspace;

    fn select(
        &self,
        _problem: &P,
        current: &EvaluatedState<P>,
        legal: LegalVariables<'_>,
        destroy: DestroySize,
        rng: &mut DeterministicRng,
        workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        select_conflict_walk::<P, V>(current, legal, destroy, rng, workspace, selected);
    }
}

#[expect(
    clippy::expect_used,
    reason = "matching state/conflict vocabularies prove every dense-id conversion"
)]
fn select_conflict_walk<P, V>(
    current: &EvaluatedState<P>,
    legal: LegalVariables<'_>,
    destroy: DestroySize,
    rng: &mut DeterministicRng,
    workspace: &mut ConflictWalkWorkspace,
    selected_output: &mut Vec<VariableId>,
) where
    P: Problem<State = Vec<V>, Evaluation = ConflictEvaluation<<P as Problem>::Quality>>,
{
    let variable_count = current.state().len();
    let conflicts = current.evaluation().conflicts();
    assert_eq!(
        usize::try_from(conflicts.variable_count()).unwrap_or(usize::MAX),
        variable_count,
        "conflict-walk selection requires the conflict vocabulary to match the state"
    );

    workspace.seed_pool.clear();
    workspace.seed_pool.extend(
        conflicts
            .variables_in_conflict()
            .filter(|variable| legal.contains(variable)),
    );
    if workspace.seed_pool.is_empty() {
        return;
    }
    let seed_index = rng
        .choose_index(workspace.seed_pool.len())
        .expect("a nonempty conflicted pool has a seed");
    let seed = workspace.seed_pool[seed_index];
    let seed_slot = seed
        .slot_within(variable_count)
        .expect("the conflict vocabulary matches the state");

    incident_conflicts(variable_count, conflicts, &mut workspace.incident);
    workspace.selected.clear();
    workspace.selected.resize(variable_count, false);
    workspace.frontier.clear();
    workspace.frontier.resize(variable_count, false);
    workspace.expanded_conflicts.clear();
    workspace.expanded_conflicts.resize(conflicts.len(), false);
    workspace.selected[seed_slot] = true;
    selected_output.push(seed);
    expand_frontier(
        seed_slot,
        conflicts,
        &workspace.incident,
        &workspace.selected,
        &mut workspace.frontier,
        &mut workspace.expanded_conflicts,
    );

    let amount = destroy.get().min(legal.len());
    let mut selected_count = 1_usize;
    while selected_count < amount {
        workspace.frontier_pool.clear();
        workspace.frontier_pool.extend(
            workspace
                .frontier
                .iter()
                .enumerate()
                .filter_map(|(slot, is_frontier)| (*is_frontier).then_some(slot))
                .filter(|slot| {
                    legal.contains(&VariableId(
                        u32::try_from(*slot).expect("a state slot fits the conflict vocabulary"),
                    ))
                }),
        );
        if workspace.frontier_pool.is_empty() {
            break;
        }
        let frontier_index = rng
            .choose_index(workspace.frontier_pool.len())
            .expect("a nonempty frontier has a selected index");
        let chosen_slot = workspace.frontier_pool[frontier_index];
        workspace.selected[chosen_slot] = true;
        workspace.frontier[chosen_slot] = false;
        selected_output.push(VariableId(
            u32::try_from(chosen_slot).expect("a state slot fits the conflict vocabulary"),
        ));
        selected_count = selected_count.saturating_add(1);
        expand_frontier(
            chosen_slot,
            conflicts,
            &workspace.incident,
            &workspace.selected,
            &mut workspace.frontier,
            &mut workspace.expanded_conflicts,
        );
    }
}

#[expect(
    clippy::expect_used,
    reason = "ConflictSet construction already proves every scope id is in vocabulary"
)]
fn incident_conflicts(
    variable_count: usize,
    conflicts: &ConflictSet,
    incident: &mut Vec<Vec<usize>>,
) {
    if incident.len() < variable_count {
        incident.resize_with(variable_count, Vec::new);
    }
    for entries in incident.iter_mut().take(variable_count) {
        entries.clear();
    }
    for (conflict_index, conflict) in conflicts.conflicts().iter().enumerate() {
        for variable in conflict.scope() {
            let slot = variable
                .slot_within(variable_count)
                .expect("the conflict vocabulary matches the state");
            incident[slot].push(conflict_index);
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "ConflictSet construction already proves every scope id is in vocabulary"
)]
fn expand_frontier(
    selected_slot: usize,
    conflicts: &ConflictSet,
    incident: &[Vec<usize>],
    selected: &[bool],
    frontier: &mut [bool],
    expanded_conflicts: &mut [bool],
) {
    for conflict_index in &incident[selected_slot] {
        if expanded_conflicts[*conflict_index] {
            continue;
        }
        expanded_conflicts[*conflict_index] = true;
        for variable in conflicts.conflicts()[*conflict_index].scope() {
            let slot = variable
                .slot_within(selected.len())
                .expect("the conflict vocabulary matches the state");
            if !selected[slot] {
                frontier[slot] = true;
            }
        }
    }
}
