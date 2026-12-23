// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Test-only candidate tampering helpers for the coupled-action contract.

use constraint_solver_example_lns_nqueens_permutation::{
    RepermuteCandidate, RepermuteColumns, RepermuteWorkspace,
};
use constraint_solver_lns::{
    AttemptedRepair, DeclaredAction, MaterializationFacts, MaterializationUsed, OrderedValues,
    RelationEdge, RelationEdges, RepairContext, RepairResult, SelectionContext,
};

use super::SelectTwoColumns;

#[derive(Clone, Copy, Debug)]
/// Deliberate malformed-candidate variants used by the typed rejection tests.
pub enum CandidateMutation {
    /// Drop one changed value while leaving the submitted state untouched.
    OneChangedValue,
    /// Swap changed-to-realized endpoints while retaining valid domains.
    MalformedRelation,
    /// Retain only one edge in the otherwise valid requested relation.
    RequestedRelation,
    /// Drop one assignment from the candidate evidence.
    FullValueOmission,
}

/// Production repair wrapper that applies one deliberate evidence mutation.
pub struct TamperedRepair {
    inner: RepermuteColumns<SelectTwoColumns>,
    mutation: CandidateMutation,
}

impl TamperedRepair {
    /// Construct a wrapper applying `mutation` to the production candidate.
    pub fn new(mutation: CandidateMutation) -> Self {
        Self {
            inner: RepermuteColumns::new(SelectTwoColumns),
            mutation,
        }
    }
}

impl constraint_solver_lns::Repair<super::PermutationNQueens> for TamperedRepair {
    type Workspace = RepermuteWorkspace<()>;

    fn new_workspace(&self) -> Self::Workspace {
        self.inner.new_workspace()
    }

    fn select<'menu>(
        &self,
        context: SelectionContext<'menu, '_, super::PermutationNQueens>,
        workspace: &mut Self::Workspace,
    ) -> constraint_solver_lns::RepairSelection<'menu, super::PermutationNQueens>
    where
        DeclaredAction: 'menu,
    {
        self.inner.select(context, workspace)
    }

    fn repair(
        &self,
        context: RepairContext<'_, super::PermutationNQueens>,
        workspace: &mut Self::Workspace,
    ) -> RepairResult<super::PermutationNQueens> {
        let result = self.inner.repair(context, workspace);
        let RepairResult::Candidate {
            attempted,
            materialized,
            used,
        } = result
        else {
            return result;
        };
        mutate_candidate(self.mutation, attempted, materialized, used)
    }
}

type WitnessProblem = super::PermutationNQueens;
type WitnessAttempt = AttemptedRepair<WitnessProblem>;
type WitnessMaterialization = MaterializationFacts<WitnessProblem>;
type WitnessMaterializationUsed = MaterializationUsed<WitnessProblem>;

fn mutate_candidate(
    mutation: CandidateMutation,
    attempted: WitnessAttempt,
    materialized: WitnessMaterialization,
    used: WitnessMaterializationUsed,
) -> RepairResult<WitnessProblem> {
    match mutation {
        CandidateMutation::OneChangedValue => one_changed_value(attempted, materialized, used),
        CandidateMutation::MalformedRelation => {
            malformed_changed_relation(attempted, materialized, used)
        }
        CandidateMutation::RequestedRelation => {
            incomplete_requested_relation(attempted, materialized, used)
        }
        CandidateMutation::FullValueOmission => full_value_omission(attempted, materialized, used),
    }
}

fn one_changed_value(
    attempted: WitnessAttempt,
    materialized: WitnessMaterialization,
    used: WitnessMaterializationUsed,
) -> RepairResult<WitnessProblem> {
    let MaterializationFacts { state, changed, .. } = materialized;
    let retained = OrderedValues::try_new(changed.as_slice()[..1].to_vec())
        .expect("the canonical exchange has two changes");
    let edge = RelationEdges::try_new(
        vec![RelationEdge::new(
            retained.as_slice()[0].clone(),
            super::VariableId(0),
        )],
        &retained,
        &OrderedValues::try_new(vec![super::VariableId(0), super::VariableId(1)])
            .expect("canonical realized scope is unique"),
    )
    .expect("one retained changed value has one valid edge");
    RepairResult::Candidate {
        attempted,
        materialized: MaterializationFacts {
            state,
            changed: retained,
            changed_to_realized: edge,
        },
        used,
    }
}

fn malformed_changed_relation(
    attempted: WitnessAttempt,
    materialized: WitnessMaterialization,
    used: WitnessMaterializationUsed,
) -> RepairResult<WitnessProblem> {
    let MaterializationFacts { state, changed, .. } = materialized;
    let realized = OrderedValues::try_new(vec![super::VariableId(0), super::VariableId(1)])
        .expect("canonical realized scope is unique");
    let edges = RelationEdges::try_new(
        changed
            .iter()
            .zip([super::VariableId(1), super::VariableId(0)])
            .map(|(change, variable)| RelationEdge::new(change.clone(), variable))
            .collect(),
        &changed,
        &realized,
    )
    .expect("swapped endpoints remain structurally valid");
    RepairResult::Candidate {
        attempted,
        materialized: MaterializationFacts {
            state,
            changed,
            changed_to_realized: edges,
        },
        used,
    }
}

fn incomplete_requested_relation(
    attempted: WitnessAttempt,
    materialized: WitnessMaterialization,
    used: WitnessMaterializationUsed,
) -> RepairResult<WitnessProblem> {
    let mut mutated_attempted = attempted;
    let action = DeclaredAction {
        destroy: super::make_destroy(2),
    };
    let requested = OrderedValues::singleton(action);
    let realized = &mutated_attempted.constructed.realized.facts.realized;
    let relation = RelationEdges::try_new(
        vec![RelationEdge::new(action, super::VariableId(0))],
        &requested,
        realized,
    )
    .expect("the incomplete relation still has valid endpoints");
    mutated_attempted
        .constructed
        .realized
        .facts
        .requested_to_realized = relation;
    RepairResult::Candidate {
        attempted: mutated_attempted,
        materialized,
        used,
    }
}

fn full_value_omission(
    attempted: WitnessAttempt,
    materialized: WitnessMaterialization,
    used: WitnessMaterializationUsed,
) -> RepairResult<WitnessProblem> {
    let AttemptedRepair {
        constructed,
        evidence,
        used: backend_used,
    } = attempted;
    let mut assignments = evidence.assignments;
    assignments.pop();
    RepairResult::Candidate {
        attempted: AttemptedRepair {
            constructed,
            evidence: RepermuteCandidate { assignments },
            used: backend_used,
        },
        materialized,
        used,
    }
}
