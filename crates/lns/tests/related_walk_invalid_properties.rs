// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated malformed-provider laws for `RelatedWalk`'s preflight boundary.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding constrains generated values before constructing fixtures"
)]

use std::{cell::Cell, num::NonZeroUsize, panic::AssertUnwindSafe};

use bolero::generator::gen_arbitrary;
use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CountedWork, CountedWorkSpec, DestroySize,
    DeterministicRng, EvaluatedCandidateFacts, EvaluatedState, EvaluationContext,
    FeasibilityFirstScore, NoQuality, OrderedValues, PhaseExecution, PhaseFailure, Problem,
    RelatedWalk, RelatedWalkWorkspace, ReproducibleRng as _, RunSetupEvaluation, VariableId,
    VariableSelectionWorkspace, ViolationCount, related::RelatedVariables, with_selected_variables,
};
use proptest::prelude::{ProptestConfig, any, proptest};

struct InvalidRelatedProblem {
    variable_count: usize,
    invalid_source: usize,
    invalid_position: usize,
    invalid_candidate: VariableId,
    invalid_arity: u32,
}

impl Problem for InvalidRelatedProblem {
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

impl RelatedVariables for InvalidRelatedProblem {
    fn related(&self, variable: VariableId, out: &mut Vec<(VariableId, u32)>) {
        if variable.slot_within(self.variable_count) != Some(self.invalid_source) {
            return;
        }
        for position in 0..=self.invalid_position {
            if position == self.invalid_position {
                out.push((self.invalid_candidate, self.invalid_arity));
            } else {
                let candidate = VariableId(
                    u32::try_from(self.invalid_source).expect("generated source fits u32"),
                );
                out.push((candidate, 2));
            }
        }
        out.push((VariableId(u32::MAX), 8));
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    match payload.downcast::<String>() {
        Ok(message) => *message,
        Err(remaining_payload) => match remaining_payload.downcast::<&'static str>() {
            Ok(message) => (*message).to_owned(),
            Err(_payload) => "non-string panic payload".to_owned(),
        },
    }
}

struct RawInvalidCase {
    count: u8,
    source: u8,
    position: u8,
    target: u32,
    arity: bool,
    seed: u64,
}

/// The law: every generated arity-zero/one occurrence is diagnosed during the
/// full-vocabulary preflight before output mutation or policy RNG consumption,
/// even when its target would later be filtered.
fn law_invalid_arity_is_diagnosed_before_rng(case: &RawInvalidCase) {
    let variable_count = usize::from(case.count.rem_euclid(8).saturating_add(1));
    let invalid_source = usize::from(case.source).rem_euclid(variable_count);
    let invalid_position = usize::from(case.position.rem_euclid(8));
    let invalid_candidate = match case.target.rem_euclid(3) {
        0 => VariableId(u32::try_from(invalid_source).expect("generated source fits u32")),
        1 => VariableId(u32::try_from(variable_count).expect("generated count fits u32")),
        _ => VariableId(case.target),
    };
    let invalid_arity = u32::from(case.arity);
    let problem = InvalidRelatedProblem {
        variable_count,
        invalid_source,
        invalid_position,
        invalid_candidate,
        invalid_arity,
    };
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8; variable_count])
        .into_parts()
        .0;
    let mut rng = DeterministicRng::with_stream(case.seed, "related-walk-v1/invalid-preflight");
    let before_rng = rng.evidence();
    let mut scratch: VariableSelectionWorkspace<RelatedWalkWorkspace> =
        VariableSelectionWorkspace::new(RelatedWalkWorkspace::default());
    let consumer_called = Cell::new(false);
    let failure = std::panic::catch_unwind(AssertUnwindSafe(|| {
        with_selected_variables(
            &problem,
            &current,
            &RelatedWalk,
            DestroySize::new(NonZeroUsize::MIN),
            &mut scratch,
            &mut rng,
            |_selection, _rng| consumer_called.set(true),
        );
    }));
    let message = panic_message(failure.expect_err("invalid provider arity must be diagnosed"));
    assert!(
        message.contains(&invalid_arity.to_string()),
        "diagnosis names the invalid arity"
    );
    assert!(
        message.contains(&invalid_position.to_string()),
        "diagnosis names the occurrence position"
    );
    assert!(
        message.contains(&invalid_source.to_string()),
        "diagnosis names the source"
    );
    assert!(
        message.contains(&invalid_candidate.0.to_string()),
        "diagnosis names the candidate"
    );
    assert!(
        !consumer_called.get(),
        "preflight cannot reach the consumer"
    );
    assert_eq!(rng.evidence(), before_rng, "preflight cannot consume RNG");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn invalid_arity_is_diagnosed_before_rng(
        count in any::<u8>(), source in any::<u8>(), position in any::<u8>(),
        target in any::<u32>(), arity in any::<bool>(), seed in any::<u64>()
    ) {
        law_invalid_arity_is_diagnosed_before_rng(&RawInvalidCase {
            count, source, position, target, arity, seed,
        });
    }
}

#[test]
fn invalid_arity_law_is_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, u8, u8, u32, bool, u64)>())
        .for_each(|(count, source, position, target, arity, seed)| {
            law_invalid_arity_is_diagnosed_before_rng(&RawInvalidCase {
                count: *count,
                source: *source,
                position: *position,
                target: *target,
                arity: *arity,
                seed: *seed,
            });
        });
}
