// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fixed known-answer contracts for the conflict-frontier control.

use std::num::NonZeroUsize;

use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, Conflict, ConflictEvaluation, ConflictSet,
    ConflictWalk, ConflictWalkWorkspace, CountedWork, CountedWorkSpec, CspProblem, DestroySize,
    DeterministicRng, EvaluatedCandidateFacts, EvaluatedState, EvaluationContext, NoQuality,
    OrderedValues, PhaseExecution, PhaseFailure, Problem, ReproducibleRng as _, RunSetupEvaluation,
    ValidationUsed, VariableId, VariableSelectionWorkspace, with_selected_variables,
};

struct MismatchedVocabulary;

impl Problem for MismatchedVocabulary {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = ConflictEvaluation<NoQuality>;
    type Inventory = ();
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
        &()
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
        (
            ConflictEvaluation::new(
                ConflictSet::new(2, vec![Conflict::new(vec![VariableId(0)])]),
                NoQuality,
            ),
            CountedWork(1),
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

#[test]
#[should_panic(expected = "conflict-walk selection requires the conflict vocabulary to match")]
fn direct_selection_refuses_a_mismatched_conflict_vocabulary() {
    let problem = MismatchedVocabulary;
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8])
        .into_parts()
        .0;
    let mut rng = DeterministicRng::new(7);
    let mut scratch = VariableSelectionWorkspace::new(ConflictWalkWorkspace::default());
    with_selected_variables(
        &problem,
        &current,
        &ConflictWalk,
        DestroySize::new(NonZeroUsize::MIN),
        &mut scratch,
        &mut rng,
        |_selection, _rng| (),
    );
}

#[test]
fn disconnected_component_underfills_with_exact_replay_evidence() {
    let mut problem = CspProblem::new();
    let variables = problem.variables(6, vec![0_u8, 1]);
    problem.constraint(
        vec![variables[0], variables[1], variables[2]],
        |values| matches!(values, [left, middle, right] if left != middle && middle != right),
    );
    problem.constraint(
        vec![variables[3], variables[4]],
        |values| matches!(values, [left, right] if left != right),
    );
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8; 6])
        .into_parts()
        .0;
    let mut rng = DeterministicRng::with_stream(5, "conflict-walk-v1/conflict-walk-kat");
    let _: Vec<VariableId> = variables;
    let mut scratch = VariableSelectionWorkspace::new(ConflictWalkWorkspace::default());
    let freed = with_selected_variables(
        &problem,
        &current,
        &ConflictWalk,
        DestroySize::new(NonZeroUsize::new(5).expect("five is nonzero")),
        &mut scratch,
        &mut rng,
        |selection, _rng| selection.ids().collect::<Vec<_>>(),
    );

    assert_eq!(freed, [VariableId(1), VariableId(0), VariableId(2)]);
    let evidence = rng.evidence();
    assert_eq!(evidence.seed, 5);
    assert_eq!(
        evidence.stream_id.as_str(),
        "conflict-walk-v1/conflict-walk-kat"
    );
    assert_eq!(evidence.draws, 3);
}
