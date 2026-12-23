// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for filtering contract-valid relationships outside the state vocabulary.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated values into representable fixtures"
)]

use std::num::NonZeroUsize;

use bolero::generator::gen_arbitrary;
use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CountedWork, CountedWorkSpec, DestroySize,
    DeterministicRng, EvaluatedCandidateFacts, EvaluatedState, EvaluationContext,
    FeasibilityFirstScore, NoQuality, OrderedValues, PhaseExecution, PhaseFailure, Problem,
    RelatedWalk, RelatedWalkWorkspace, ReproducibleRng as _, RunSetupEvaluation, VariableId,
    VariableSelectionWorkspace, ViolationCount, related::RelatedVariables, with_selected_variables,
};
use proptest::prelude::{ProptestConfig, any, proptest};

#[derive(Clone, Debug)]
struct OutOfRangeCase {
    variable_count: usize,
    polluted_source: usize,
    out_of_range_candidate: VariableId,
    arity: u32,
    destroy: DestroySize,
    seed: u64,
}

impl OutOfRangeCase {
    fn from_raw(
        count_tag: u8,
        source_tag: u8,
        candidate_tag: u16,
        arity_tag: u16,
        destroy_tag: u8,
        seed: u64,
    ) -> Self {
        let variable_count = usize::from(count_tag.rem_euclid(8).saturating_add(2));
        let polluted_source = usize::from(source_tag).rem_euclid(variable_count);
        let candidate_offset = u32::from(candidate_tag).saturating_add(1);
        let variable_count_u32 =
            u32::try_from(variable_count).expect("generated variable counts fit u32");
        let out_of_range_candidate = VariableId(variable_count_u32 + candidate_offset);
        let arity = u32::from(arity_tag).saturating_add(2);
        let destroy_value = usize::from(destroy_tag)
            .rem_euclid(variable_count.saturating_sub(1))
            .saturating_add(2);
        Self {
            variable_count,
            polluted_source,
            out_of_range_candidate,
            arity,
            destroy: DestroySize::new(
                NonZeroUsize::new(destroy_value).expect("normalized destroy sizes are nonzero"),
            ),
            seed,
        }
    }
}

struct RangeFilteringProblem<'case> {
    case: &'case OutOfRangeCase,
    include_out_of_range: bool,
}

impl Problem for RangeFilteringProblem<'_> {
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

impl RelatedVariables for RangeFilteringProblem<'_> {
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        let Some(source) = variable.slot_within(self.case.variable_count) else {
            return;
        };
        let next = source
            .saturating_add(1)
            .rem_euclid(self.case.variable_count);
        out.push((
            VariableId(u32::try_from(next).expect("generated variables fit u32")),
            self.case.arity,
        ));
        if self.include_out_of_range && source == self.case.polluted_source {
            out.push((self.case.out_of_range_candidate, self.case.arity));
        }
    }
}

fn run(
    case: &OutOfRangeCase,
    include_out_of_range: bool,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    let problem = RangeFilteringProblem {
        case,
        include_out_of_range,
    };
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8; case.variable_count])
        .into_parts()
        .0;
    let mut rng = DeterministicRng::with_stream(case.seed, "related-walk-v1/out-of-range");
    let mut scratch = VariableSelectionWorkspace::new(RelatedWalkWorkspace::default());
    let freed = with_selected_variables(
        &problem,
        &current,
        &RelatedWalk,
        case.destroy,
        &mut scratch,
        &mut rng,
        |selection, _rng| selection.ids().collect::<Vec<_>>(),
    );
    (freed, rng.evidence())
}

/// The law: adding contract-valid occurrences whose candidates are outside the
/// evaluated state vocabulary changes neither selection nor RNG evidence.
fn law_valid_out_of_range_occurrences_are_filtered(case: &OutOfRangeCase) {
    let filtered_oracle = run(case, false);
    let polluted = run(case, true);
    assert_eq!(
        polluted, filtered_oracle,
        "out-of-range occurrences are removed before policy sampling"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn valid_out_of_range_occurrences_are_filtered(
        count in any::<u8>(), source in any::<u8>(), candidate in any::<u16>(),
        arity in any::<u16>(), destroy in any::<u8>(), seed in any::<u64>()
    ) {
        law_valid_out_of_range_occurrences_are_filtered(&OutOfRangeCase::from_raw(
            count, source, candidate, arity, destroy, seed,
        ));
    }
}

#[test]
fn valid_out_of_range_occurrence_law_is_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, u8, u16, u16, u8, u64)>())
        .for_each(|(count, source, candidate, arity, destroy, seed)| {
            law_valid_out_of_range_occurrences_are_filtered(&OutOfRangeCase::from_raw(
                *count, *source, *candidate, *arity, *destroy, *seed,
            ));
        });
}
