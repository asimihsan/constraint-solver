// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Fixed replay, reach, and cost-envelope contracts for `RelatedWalk`.

#![allow(
    clippy::expect_used,
    reason = "KAT scaffolding fails loudly when its fixed fixture is invalid"
)]

use std::num::NonZeroUsize;

use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CountedWork, CountedWorkSpec, CspProblem,
    DestroySize, DeterministicRng, EvaluatedCandidateFacts, EvaluatedState, EvaluationContext,
    FeasibilityFirstScore, NoQuality, OrderedValues, PhaseExecution, PhaseFailure, Problem,
    RelatedWalk, RelatedWalkWorkspace, ReproducibleRng as _, RunSetupEvaluation, VariableId,
    VariableSelectionWorkspace, ViolationCount, related::RelatedVariables, with_selected_variables,
};

fn destroy(value: usize) -> DestroySize {
    DestroySize::new(NonZeroUsize::new(value).expect("KAT destroy sizes are nonzero"))
}

fn select<P>(
    problem: &P,
    current: &EvaluatedState<P>,
    destroy: DestroySize,
    rng: &mut DeterministicRng,
) -> Vec<VariableId>
where
    P: RelatedVariables<State = Vec<u8>>,
{
    let mut scratch: VariableSelectionWorkspace<RelatedWalkWorkspace> =
        VariableSelectionWorkspace::new(RelatedWalkWorkspace::default());
    with_selected_variables(
        problem,
        current,
        &RelatedWalk,
        destroy,
        &mut scratch,
        rng,
        |selection, _rng| selection.ids().collect(),
    )
}

#[test]
fn binary_and_arity_eight_occurrences_reach_a_satisfied_static_neighbour() {
    let mut problem = CspProblem::new();
    let variables = problem.variables(8, vec![0_u8]);
    problem.constraint(vec![variables[0], variables[1]], |_values| true);
    problem.constraint(variables, |_values| true);
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8; 8])
        .into_parts()
        .0;
    assert!(
        current.evaluation().conflicts().is_empty(),
        "the selected structural neighbour is currently unconflicted"
    );
    let mut rng = DeterministicRng::with_stream(21, "related-walk-v1/fixed-kat");
    let freed = select(&problem, &current, destroy(2), &mut rng);

    assert_eq!(
        freed,
        [VariableId(0), VariableId(1)],
        "the fixed replay reaches the binary satisfied neighbour"
    );
    let evidence = rng.evidence();
    assert_eq!(evidence.seed, 21, "the replay preserves the pinned seed");
    assert_eq!(
        evidence.stream_id.as_str(),
        "related-walk-v1/fixed-kat",
        "the replay preserves the pinned stream"
    );
    assert_eq!(evidence.draws, 4, "the replay preserves its draw count");
}

struct ExtremeEnvelope;

impl Problem for ExtremeEnvelope {
    type State = Vec<u8>;
    type Quality = NoQuality;
    type Evaluation = FeasibilityFirstScore<NoQuality>;
    type Inventory = ();
    type StateKey = Vec<u8>;
    type Menu = Vec<()>;
    type ActionEvidence = ();
    type CandidateEvidence = ();
    type RequestAtom = ();
    type RealizedAtom = ();
    type DecisionAtom = ();
    type DecisionValue = u8;
    type RealizationValidationError = ();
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
    ) -> (Self::Evaluation, CountedWork) {
        (
            FeasibilityFirstScore::new(ViolationCount::new(0), NoQuality),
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
    ) -> PhaseExecution<(), CountedWork, Self::FinalValidationError> {
        PhaseExecution::completed((), CountedWork(1))
    }
}

impl RelatedVariables for ExtremeEnvelope {
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        let candidate = if variable == VariableId(0) {
            VariableId(1)
        } else {
            VariableId(0)
        };
        out.push((candidate, 2));
        out.extend(std::iter::repeat_n((candidate, u32::MAX), 1_023_usize));
    }
}

#[test]
fn extreme_arity_ratio_has_a_measured_bounded_replay_census() {
    let problem = ExtremeEnvelope;
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8; 2])
        .into_parts()
        .0;
    let mut total_draws = 0_u128;
    let mut maximum_draws = 0_u128;
    for seed in 0..4_096_u64 {
        let mut rng = DeterministicRng::with_stream(seed, "related-walk-v1/extreme-census");
        let freed = select(&problem, &current, destroy(2), &mut rng);
        assert_eq!(freed.len(), 2, "every census replay fills destroy two");
        let draws = rng.evidence().draws;
        total_draws = total_draws.saturating_add(draws);
        maximum_draws = maximum_draws.max(draws);
    }
    assert_eq!(total_draws, 14_319, "the census total draw count is pinned");
    assert_eq!(maximum_draws, 4, "the census maximum draw count is pinned");
}

#[test]
fn destroy_one_consumes_only_the_seed_draw() {
    let problem = ExtremeEnvelope;
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8; 2])
        .into_parts()
        .0;
    let mut rng = DeterministicRng::with_stream(5, "related-walk-v1/destroy-one");
    let freed = select(&problem, &current, destroy(1), &mut rng);
    assert_eq!(freed.len(), 1, "destroy one selects exactly its seed");
    assert_eq!(
        rng.evidence().draws,
        1,
        "destroy one consumes only the seed draw"
    );
}
