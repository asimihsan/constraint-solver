// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Shared generated-hypergraph fixture for selector laws.

#![allow(
    clippy::redundant_pub_crate,
    reason = "the private module is path-included by two separate integration-test crates"
)]

use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, Conflict, ConflictEvaluation, ConflictSet,
    CountedWork, CountedWorkSpec, DestroySize, DeterministicRng, EvaluatedCandidateFacts,
    EvaluatedState, EvaluationContext, NoQuality, OrderedValues, PhaseExecution, PhaseFailure,
    Problem, RelatedVariables, ReproducibleRng as _, RunSetupEvaluation, SelectFreed,
    ValidationUsed, VariableId, VariableSelectionWorkspace, with_selected_variables,
};

#[derive(Clone, Debug)]
pub(crate) struct HypergraphProblem {
    variable_count: u32,
    scopes: Vec<Vec<VariableId>>,
}

impl HypergraphProblem {
    pub(crate) fn new(variable_count: usize, scopes: &[Vec<VariableId>]) -> Self {
        Self {
            variable_count: u32::try_from(variable_count).expect("generated vocabulary fits u32"),
            scopes: scopes.to_vec(),
        }
    }
}

impl Problem for HypergraphProblem {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = Vec<Vec<VariableId>>;
    type StateKey = Vec<u8>;
    type Menu = Vec<()>;
    type ActionEvidence = ();
    type CandidateEvidence = ();
    type RequestAtom = ();
    type RealizedAtom = ();
    type DecisionAtom = ();
    type DecisionValue = ();
    type RealizationValidationError = PhaseFailure;
    type FinalValidationError = PhaseFailure;
    type Work = CountedWorkSpec;

    fn inventory(&self) -> &Self::Inventory {
        &self.scopes
    }

    fn state_key<'state>(&self, state: &'state Self::State) -> &'state Self::StateKey {
        state
    }

    fn legal_menu(&self, _state: &EvaluatedState<Self>) -> Self::Menu {
        Vec::new()
    }

    fn requested_scope(&self, _action: &Self::ActionEvidence) -> OrderedValues<Self::RequestAtom> {
        OrderedValues::singleton(())
    }

    fn evaluate_with_work(
        &self,
        _state: &Self::State,
        _context: EvaluationContext,
    ) -> (
        Self::Evaluation,
        constraint_solver_lns::EvaluationUsed<Self>,
    ) {
        let conflicts = self.scopes.iter().cloned().map(Conflict::new).collect();
        (
            ConflictEvaluation::new(ConflictSet::new(self.variable_count, conflicts), NoQuality),
            CountedWork(u64::from(self.variable_count)),
        )
    }

    fn validate_candidate_submission(
        &self,
        _current: &EvaluatedState<Self>,
        _facts: &CandidateFacts<Self>,
        _state: &Self::State,
    ) -> Result<(), CandidateValidationError<Self>> {
        Ok(())
    }

    fn validate_evaluated_candidate(
        &self,
        _current: &EvaluatedState<Self>,
        _candidate: &EvaluatedCandidateFacts<'_, Self>,
    ) -> PhaseExecution<(), ValidationUsed<Self>, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

impl RelatedVariables for HypergraphProblem {
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        for scope in &self.scopes {
            if !scope.contains(&variable) {
                continue;
            }
            let arity = u32::try_from(scope.len()).expect("generated scopes fit u32");
            out.extend(
                scope
                    .iter()
                    .copied()
                    .filter(|other| *other != variable)
                    .map(|other| (other, arity)),
            );
        }
    }
}

pub(crate) fn normalized_scope(raw: Vec<u8>, variable_count: usize) -> Option<Vec<VariableId>> {
    if variable_count == 0 {
        return None;
    }
    let mut seen = vec![false; variable_count];
    let scope: Vec<VariableId> = raw
        .into_iter()
        .take(variable_count.saturating_mul(2))
        .filter_map(|raw_slot| {
            let slot = usize::from(raw_slot).rem_euclid(variable_count);
            if seen[slot] {
                None
            } else {
                seen[slot] = true;
                Some(VariableId(
                    u32::try_from(slot).expect("generated slots fit VariableId"),
                ))
            }
        })
        .collect();
    (!scope.is_empty()).then_some(scope)
}

pub(crate) struct SelectorRun<'fixture> {
    variable_count: usize,
    scopes: &'fixture [Vec<VariableId>],
    destroy: DestroySize,
    seed: u64,
    stream: &'fixture str,
}

impl<'fixture> SelectorRun<'fixture> {
    pub(crate) const fn new(
        variable_count: usize,
        scopes: &'fixture [Vec<VariableId>],
        destroy: DestroySize,
        seed: u64,
        stream: &'fixture str,
    ) -> Self {
        Self {
            variable_count,
            scopes,
            destroy,
            seed,
            stream,
        }
    }
}

pub(crate) fn run_selector(
    selector: &impl SelectFreed<HypergraphProblem>,
    run: SelectorRun<'_>,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    let mut workspace = VariableSelectionWorkspace::new(selector.new_workspace());
    run_selector_with_workspace(selector, run, &mut workspace)
}

pub(crate) fn run_selector_with_workspace<S>(
    selector: &S,
    run: SelectorRun<'_>,
    workspace: &mut VariableSelectionWorkspace<S::Workspace>,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence)
where
    S: SelectFreed<HypergraphProblem>,
{
    let problem = HypergraphProblem::new(run.variable_count, run.scopes);
    let current: EvaluatedState<HypergraphProblem> =
        RunSetupEvaluation::evaluate(&problem, vec![0_u8; run.variable_count])
            .into_parts()
            .0;
    let mut rng = DeterministicRng::with_stream(run.seed, run.stream);
    let freed = with_selected_variables(
        &problem,
        &current,
        selector,
        run.destroy,
        workspace,
        &mut rng,
        |selection, _rng| selection.ids().collect(),
    );
    (freed, rng.evidence())
}
