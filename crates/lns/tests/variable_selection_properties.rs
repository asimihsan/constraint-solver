// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://www.mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for state-bound variable selection over opaque states.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding normalizes generated values before constructing fixtures"
)]

use bolero::generator::gen_arbitrary;
use constraint_solver_lns::{
    CandidateFacts, CandidateValidationError, CountedWork, CountedWorkSpec, DestroySize,
    DeterministicRng, EvaluatedCandidateFacts, EvaluatedState, EvaluationContext,
    FeasibilityFirstScore, LegalVariables, NoQuality, OrderedValues, PhaseExecution, PhaseFailure,
    Problem, RandomK, ReproducibleRng as _, ReservoirSampleExt as _, RunSetupEvaluation,
    SelectFreed, VariableId, VariableSelectionDomain, VariableSelectionWorkspace, ViolationCount,
    with_selected_variables,
};
use proptest::{
    collection::vec,
    prelude::{ProptestConfig, Strategy, any, proptest},
};
use std::cell::Cell;
use std::num::NonZeroUsize;
use std::panic::{AssertUnwindSafe, catch_unwind};
macro_rules! zero_violation_problem {
    ($problem:ty, $state:ty) => {
        impl Problem for $problem {
            type State = $state;
            type Quality = NoQuality;
            type Evaluation = FeasibilityFirstScore<NoQuality>;
            type Inventory = ();
            type StateKey = $state;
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
            fn requested_scope(&self, _action: &()) -> OrderedValues<()> {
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
    };
}

fn evaluated<P: Problem>(problem: &P, state: P::State) -> EvaluatedState<P> {
    RunSetupEvaluation::evaluate(problem, state).into_parts().0
}
#[derive(Clone, Debug, Eq, PartialEq)]
struct OpaqueState {
    serial: u8,
    bound: usize,
    legal: Vec<VariableId>,
}
#[derive(Clone, Copy, Debug)]
struct OpaqueProblem;
zero_violation_problem!(OpaqueProblem, OpaqueState);

impl VariableSelectionDomain for OpaqueProblem {
    fn legal_variables(&self, current: &EvaluatedState<Self>, out: &mut Vec<VariableId>) -> usize {
        out.extend_from_slice(&current.state().legal);
        current.state().bound
    }
}
#[derive(Clone, Debug)]
struct ScriptedSelector {
    selected: Vec<VariableId>,
}

impl SelectFreed<OpaqueProblem> for ScriptedSelector {
    type Workspace = ();

    fn select(
        &self,
        _problem: &OpaqueProblem,
        _current: &EvaluatedState<OpaqueProblem>,
        _legal: LegalVariables<'_>,
        _destroy: DestroySize,
        rng: &mut DeterministicRng,
        _workspace: &mut Self::Workspace,
        selected: &mut Vec<VariableId>,
    ) {
        let _selector_draw = rng.next_bool();
        assert!(selected.is_empty(), "selector output must start empty");
        selected.extend_from_slice(&self.selected);
    }
}
#[derive(Clone, Debug)]
struct SelectionCase {
    state: OpaqueState,
    selected: Vec<VariableId>,
    destroy: DestroySize,
    seed: u64,
}
impl SelectionCase {
    fn from_raw(
        bound_tag: u8,
        legal_tags: Vec<u8>,
        selected_tags: Vec<u8>,
        destroy_tag: u8,
        serial: u8,
        seed: u64,
    ) -> Self {
        let bound = usize::from(bound_tag.rem_euclid(64)).saturating_add(1);
        let mut legal = Vec::new();
        for tag in legal_tags.into_iter().take(80) {
            let slot = usize::from(tag).rem_euclid(bound);
            let id = VariableId(u32::try_from(slot).expect("generated bounds fit u32"));
            if !legal.contains(&id) {
                legal.push(id);
            }
        }
        if legal.is_empty() {
            legal.push(VariableId(0));
        }
        let destroy_value = usize::from(destroy_tag)
            .rem_euclid(legal.len().saturating_add(3))
            .saturating_add(1);
        let destroy = DestroySize::new(
            NonZeroUsize::new(destroy_value).expect("normalized destroy is nonzero"),
        );
        let mut selected = Vec::new();
        for tag in selected_tags.into_iter().take(80) {
            let index = usize::from(tag).rem_euclid(legal.len());
            let id = legal[index];
            if !selected.contains(&id) && selected.len() < destroy.get() {
                selected.push(id);
            }
        }
        Self {
            state: OpaqueState {
                serial,
                bound,
                legal,
            },
            selected,
            destroy,
            seed,
        }
    }
}
fn selection_cases() -> impl Strategy<Value = SelectionCase> {
    (
        any::<u8>(),
        vec(any::<u8>(), 0..=80),
        vec(any::<u8>(), 0..=80),
        any::<u8>(),
        any::<u8>(),
        any::<u64>(),
    )
        .prop_map(|(bound, legal, selected, destroy, serial, seed)| {
            SelectionCase::from_raw(bound, legal, selected, destroy, serial, seed)
        })
}

fn law_valid_selection_is_state_bound_and_replays(case: &SelectionCase) {
    let run = || {
        let problem = OpaqueProblem;
        let current = evaluated(&problem, case.state.clone());
        let selector = ScriptedSelector {
            selected: case.selected.clone(),
        };
        let mut rng = DeterministicRng::new(case.seed);
        let mut workspace = VariableSelectionWorkspace::new(());
        let (serial, ids, slots) = with_selected_variables(
            &problem,
            &current,
            &selector,
            case.destroy,
            &mut workspace,
            &mut rng,
            |selection, _rng| {
                assert!(
                    std::ptr::eq(selection.current(), &raw const current),
                    "selection must carry the exact evaluated-state reference"
                );
                (
                    selection.current().state().serial,
                    selection.ids().collect::<Vec<_>>(),
                    selection.slots().collect::<Vec<_>>(),
                )
            },
        );
        (serial, ids, slots, rng.evidence())
    };

    let first = run();
    let second = run();
    assert_eq!(first, second, "equal selection inputs must replay exactly");
    assert_eq!(first.0, case.state.serial, "selection must carry its state");
    assert_eq!(first.1, case.selected, "selected order must be preserved");
    let expected_slots: Vec<usize> = case
        .selected
        .iter()
        .map(|id| {
            id.slot_within(case.state.bound)
                .expect("normalized selected ids stay in range")
        })
        .collect();
    assert_eq!(first.2, expected_slots, "slots must follow selected order");
    assert!(first.3.draws > 0, "the selector must exercise RNG replay");
}
fn law_random_k_preserves_opaque_domain_replay(case: &SelectionCase) {
    let amount = case.destroy.get().min(case.state.legal.len());
    let mut oracle_rng = DeterministicRng::new(case.seed);
    let expected = case
        .state
        .legal
        .iter()
        .copied()
        .reservoir_sample(&mut oracle_rng, amount);

    let problem = OpaqueProblem;
    let current = evaluated(&problem, case.state.clone());
    let mut actual_rng = DeterministicRng::new(case.seed);
    let mut workspace = VariableSelectionWorkspace::new(());
    let actual = with_selected_variables(
        &problem,
        &current,
        &RandomK,
        case.destroy,
        &mut workspace,
        &mut actual_rng,
        |selection, _rng| selection.ids().collect::<Vec<_>>(),
    );
    assert_eq!(actual, expected, "RandomK must sample the declared domain");
    assert_eq!(
        actual_rng.evidence(),
        oracle_rng.evidence(),
        "opaque-domain RandomK RNG evidence must match the reservoir oracle"
    );
}

#[derive(Clone, Copy, Debug)]
struct VectorProblem;
zero_violation_problem!(VectorProblem, Vec<u8>);
fn law_random_k_preserves_vec_replay(length_tag: u8, destroy_tag: u8, seed: u64) {
    let length = usize::from(length_tag.rem_euclid(24));
    let destroy_value = usize::from(destroy_tag)
        .rem_euclid(length.saturating_add(4))
        .saturating_add(1);
    let destroy =
        DestroySize::new(NonZeroUsize::new(destroy_value).expect("normalized destroy is nonzero"));

    let mut oracle_rng = DeterministicRng::new(seed);
    let amount = destroy.get().min(length);
    let expected: Vec<VariableId> = (0..length)
        .reservoir_sample(&mut oracle_rng, amount)
        .into_iter()
        .map(|slot| VariableId(u32::try_from(slot).expect("generated lengths fit u32")))
        .collect();

    let problem = VectorProblem;
    let current = evaluated(&problem, vec![0_u8; length]);
    let mut actual_rng = DeterministicRng::new(seed);
    let mut workspace = VariableSelectionWorkspace::new(());
    let actual = with_selected_variables(
        &problem,
        &current,
        &RandomK,
        destroy,
        &mut workspace,
        &mut actual_rng,
        |selection, _rng| selection.ids().collect::<Vec<_>>(),
    );
    assert_eq!(actual, expected, "RandomK output order must stay identical");
    assert_eq!(
        actual_rng.evidence(),
        oracle_rng.evidence(),
        "RandomK RNG evidence must stay identical"
    );
}

#[derive(Clone, Copy, Debug)]
enum InvalidSelection {
    ForgedMember,
    Duplicate,
    Oversized,
    OutOfRange,
}
fn invalid_case(
    kind: InvalidSelection,
    _seed: u64,
) -> (OpaqueState, ScriptedSelector, DestroySize) {
    let state = OpaqueState {
        serial: 7,
        bound: 3,
        legal: vec![VariableId(0), VariableId(2)],
    };
    let (selected, destroy) = match kind {
        InvalidSelection::ForgedMember => {
            (vec![VariableId(1)], DestroySize::new(NonZeroUsize::MIN))
        }
        InvalidSelection::Duplicate => (
            vec![VariableId(0), VariableId(0)],
            DestroySize::new(NonZeroUsize::new(2).expect("two is nonzero")),
        ),
        InvalidSelection::Oversized => (
            vec![VariableId(0), VariableId(2)],
            DestroySize::new(NonZeroUsize::MIN),
        ),
        InvalidSelection::OutOfRange => (vec![VariableId(3)], DestroySize::new(NonZeroUsize::MIN)),
    };
    (state, ScriptedSelector { selected }, destroy)
}

fn law_invalid_selection_is_rejected_before_consumer(kind: InvalidSelection, seed: u64) {
    let problem = OpaqueProblem;
    let (state, selector, destroy) = invalid_case(kind, seed);
    let current = evaluated(&problem, state);
    let consumed = Cell::new(0_usize);
    let mut rng = DeterministicRng::new(seed);
    let mut workspace = VariableSelectionWorkspace::new(());
    let failure = catch_unwind(AssertUnwindSafe(|| {
        with_selected_variables(
            &problem,
            &current,
            &selector,
            destroy,
            &mut workspace,
            &mut rng,
            |_selection, _rng| consumed.set(consumed.get().saturating_add(1)),
        );
    }));
    assert!(failure.is_err(), "invalid selector output must be rejected");
    assert_eq!(consumed.get(), 0, "validation must precede repair work");
}

#[derive(Clone, Copy)]
enum InvalidDomain {
    Duplicate,
    OutOfRange,
}
fn law_invalid_domain_is_rejected_before_consumer(
    kind: InvalidDomain,
    strategy_tag: u8,
    seed: u64,
) {
    let problem = OpaqueProblem;
    let (legal_len, bound, stride) = match strategy_tag.rem_euclid(3) {
        0 => (2_usize, 2_usize, 1_u32),
        1 => (33_usize, 64_usize, 1_u32),
        _ => (33_usize, 512_usize, 8_u32),
    };
    let mut legal: Vec<VariableId> = (0..legal_len)
        .map(|slot| VariableId(u32::try_from(slot).expect("generated slot fits u32") * stride))
        .collect();
    match kind {
        InvalidDomain::Duplicate => legal[legal_len.saturating_sub(1)] = legal[0],
        InvalidDomain::OutOfRange => {
            legal[legal_len.saturating_sub(1)] =
                VariableId(u32::try_from(bound).expect("generated bound fits u32"));
        }
    }
    let state = OpaqueState {
        serial: 9,
        bound,
        legal,
    };
    let current = evaluated(&problem, state);
    let selector = ScriptedSelector {
        selected: Vec::new(),
    };
    let consumed = Cell::new(0_usize);
    let mut rng = DeterministicRng::new(seed);
    let before_rng = rng.evidence();
    let mut workspace = VariableSelectionWorkspace::new(());
    let failure = catch_unwind(AssertUnwindSafe(|| {
        with_selected_variables(
            &problem,
            &current,
            &selector,
            DestroySize::new(NonZeroUsize::MIN),
            &mut workspace,
            &mut rng,
            |_selection, _rng| consumed.set(consumed.get().saturating_add(1)),
        );
    }));
    assert!(failure.is_err(), "invalid legal domain must be rejected");
    assert_eq!(consumed.get(), 0, "domain validation must precede repair");
    assert_eq!(
        rng.evidence(),
        before_rng,
        "domain validation precedes selector RNG"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn valid_selection_is_state_bound_and_replays(case in selection_cases()) {
        law_valid_selection_is_state_bound_and_replays(&case);
        law_random_k_preserves_opaque_domain_replay(&case);
    }

    #[test]
    fn invalid_selection_is_rejected_before_consumer(
        kind_tag in any::<u8>(), seed in any::<u64>()
    ) {
        let kinds = [
            InvalidSelection::ForgedMember,
            InvalidSelection::Duplicate,
            InvalidSelection::Oversized,
            InvalidSelection::OutOfRange,
        ];
        let kind = kinds[usize::from(kind_tag.rem_euclid(4))];
        law_invalid_selection_is_rejected_before_consumer(kind, seed);
    }

    #[test]
    fn invalid_domain_is_rejected_before_consumer(
        kind_tag in any::<bool>(), strategy_tag in any::<u8>(), seed in any::<u64>()
    ) {
        let kind = if kind_tag {
            InvalidDomain::Duplicate
        } else {
            InvalidDomain::OutOfRange
        };
        law_invalid_domain_is_rejected_before_consumer(kind, strategy_tag, seed);
    }

    #[test]
    fn random_k_preserves_vec_replay(
        length in any::<u8>(), destroy in any::<u8>(), seed in any::<u64>()
    ) {
        law_random_k_preserves_vec_replay(length, destroy, seed);
    }

}

#[test]
fn selection_laws_are_also_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, Vec<u8>, Vec<u8>, u8, u8, u64)>())
        .for_each(|(bound, legal, selected, destroy, serial, seed)| {
            let case = SelectionCase::from_raw(
                *bound,
                legal.clone(),
                selected.clone(),
                *destroy,
                *serial,
                *seed,
            );
            law_valid_selection_is_state_bound_and_replays(&case);
            law_random_k_preserves_opaque_domain_replay(&case);
            law_random_k_preserves_vec_replay(*bound, *destroy, *seed);
            let invalid_domain = if bound.rem_euclid(2) == 0 {
                InvalidDomain::Duplicate
            } else {
                InvalidDomain::OutOfRange
            };
            law_invalid_domain_is_rejected_before_consumer(invalid_domain, *bound, *seed);
        });
}
