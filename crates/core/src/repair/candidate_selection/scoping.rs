// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared helpers for scoped candidate-selection repair assembly.

#![allow(
    clippy::pub_with_shorthand,
    reason = "rustfmt rewrites pub(in super) to pub(super), while plain pub would leak helper functions"
)]

use std::collections::{BTreeMap, BTreeSet};

use crate::CandidateTupleCost;
use crate::{
    CandidateCost, CandidateRef, CandidateSelectionAssignment, CandidateSelectionItem,
    CandidateSelectionProblem, EntityId,
};

use super::{FrozenConflictPruning, RepairEvidence};

pub(super) fn pruned_candidates_by_item(
    pruning: &FrozenConflictPruning,
) -> BTreeMap<&EntityId, BTreeSet<&EntityId>> {
    let mut pruned_by_item = BTreeMap::new();
    for candidate in pruning.pruned_candidates() {
        pruned_by_item
            .entry(&candidate.item)
            .or_insert_with(BTreeSet::new)
            .insert(&candidate.candidate);
    }
    pruned_by_item
}

pub(super) fn is_pruned(
    pruned_candidates: &BTreeMap<&EntityId, BTreeSet<&EntityId>>,
    item: &EntityId,
    candidate: &EntityId,
) -> bool {
    pruned_candidates
        .get(item)
        .is_some_and(|candidates| candidates.contains(candidate))
}

pub(super) fn scoped_evidence(
    full_problem: &CandidateSelectionProblem,
    scoped_problem: &CandidateSelectionProblem,
    frozen_assignment: &crate::CandidateSelectionAssignment,
    pruning: &FrozenConflictPruning,
) -> Vec<RepairEvidence> {
    let mut evidence = vec![
        RepairEvidence::CandidateSelectionRepairSourceModel {
            name: full_problem.name.clone(),
        },
        RepairEvidence::ScopedCandidateSelectionItemCount {
            count: crate::repair::evidence_count(scoped_problem.items.len()),
        },
        RepairEvidence::ScopedCandidateSelectionCandidateCount {
            count: crate::repair::evidence_count(candidate_count(scoped_problem)),
        },
        RepairEvidence::ScopedCandidateSelectionConflictCount {
            count: crate::repair::evidence_count(scoped_problem.conflicts.len()),
        },
        RepairEvidence::ScopedCandidateSelectionCostCount {
            count: crate::repair::evidence_count(scoped_problem.costs.len()),
        },
        RepairEvidence::ScopedCandidateSelectionTupleCostCount {
            count: crate::repair::evidence_count(scoped_problem.tuple_costs.len()),
        },
        RepairEvidence::FrozenCandidateSelectionAssignmentCount {
            count: crate::repair::evidence_count(frozen_assignment.choices.len()),
        },
    ];
    if !pruning.is_empty() {
        evidence.push(
            RepairEvidence::CandidateSelectionFrozenConflictPrunedCandidateCount {
                count: crate::repair::evidence_count(pruning.pruned_candidate_count()),
            },
        );
        evidence.push(
            RepairEvidence::CandidateSelectionFrozenConflictPrunedPairCount {
                count: crate::repair::evidence_count(pruning.conflict_pair_count()),
            },
        );
    }
    evidence
}

pub(super) fn detailed_pruning_evidence(pruning: &FrozenConflictPruning) -> Vec<RepairEvidence> {
    pruning
        .entries()
        .flat_map(|entry| {
            entry.frozen_blockers().map(move |frozen| {
                RepairEvidence::CandidateSelectionFrozenConflictPruned {
                    pruned: entry.pruned_candidate().clone(),
                    frozen: frozen.clone(),
                }
            })
        })
        .collect()
}

pub(super) fn candidate_count(problem: &CandidateSelectionProblem) -> usize {
    problem.items.iter().map(|item| item.candidates.len()).sum()
}

pub(super) fn has_candidate(item: &CandidateSelectionItem, candidate: &EntityId) -> bool {
    item.candidates.iter().any(|option| &option.id == candidate)
}

pub(super) fn scoped_costs(
    problem: &CandidateSelectionProblem,
    free_item_ids: &BTreeSet<&EntityId>,
    frozen_assignment: &CandidateSelectionAssignment,
    pruned_candidates: &BTreeMap<&EntityId, BTreeSet<&EntityId>>,
) -> ScopedCandidateCosts {
    let mut scoped = ScopedCandidateCosts::default();
    scoped.costs.extend(
        problem
            .costs
            .iter()
            .filter(|cost| {
                is_available_free_candidate(free_item_ids, pruned_candidates, &cost.candidate)
            })
            .cloned(),
    );
    for cost in &problem.tuple_costs {
        scoped.push_tuple_cost(cost, free_item_ids, frozen_assignment, pruned_candidates);
    }
    scoped
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct ScopedCandidateCosts {
    costs: Vec<CandidateCost>,
    tuple_costs: Vec<CandidateTupleCost>,
}

impl ScopedCandidateCosts {
    pub(super) fn install_into(self, problem: &mut CandidateSelectionProblem) {
        problem.costs = self.costs;
        problem.tuple_costs = self.tuple_costs;
    }

    fn push_tuple_cost(
        &mut self,
        cost: &CandidateTupleCost,
        free_item_ids: &BTreeSet<&EntityId>,
        frozen_assignment: &CandidateSelectionAssignment,
        pruned_candidates: &BTreeMap<&EntityId, BTreeSet<&EntityId>>,
    ) {
        let mut free_candidates = Vec::new();
        for candidate in &cost.candidates {
            if is_available_free_candidate(free_item_ids, pruned_candidates, candidate) {
                free_candidates.push(candidate.clone());
                continue;
            }
            if !frozen_assignment.selects(candidate) {
                return;
            }
        }
        match free_candidates.len() {
            0 => {}
            1 => self
                .costs
                .push(project_tuple_cost(cost, &free_candidates[0])),
            _ => {
                let mut scoped_cost = cost.clone();
                scoped_cost.candidates = free_candidates;
                self.tuple_costs.push(scoped_cost);
            }
        }
    }
}

fn is_available_free_candidate(
    free_item_ids: &BTreeSet<&EntityId>,
    pruned_candidates: &BTreeMap<&EntityId, BTreeSet<&EntityId>>,
    candidate: &CandidateRef,
) -> bool {
    free_item_ids.contains(&candidate.item)
        && !is_pruned(pruned_candidates, &candidate.item, &candidate.candidate)
}

fn project_tuple_cost(cost: &CandidateTupleCost, candidate: &CandidateRef) -> CandidateCost {
    CandidateCost::new(
        candidate.clone(),
        cost.feature.clone(),
        cost.weight,
        cost.value,
        cost.description.clone(),
    )
    .with_sources(cost.sources.clone())
}
