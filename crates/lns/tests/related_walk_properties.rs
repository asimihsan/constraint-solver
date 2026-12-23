// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for arity-discounted structural/uniform selection.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding constrains generated values before constructing fixtures"
)]

use std::num::NonZeroUsize;

use bolero::generator::gen_arbitrary;
use constraint_solver_lns::{
    CspProblem, DestroySize, DeterministicRng, NoQuality, RelatedWalk, RelatedWalkWorkspace,
    ReproducibleRng as _, RunSetupEvaluation, VariableId, VariableSelectionWorkspace,
    with_selected_variables,
};
use proptest::{
    collection::vec,
    prelude::{ProptestConfig, Strategy, any, proptest},
};

#[path = "support/hypergraph.rs"]
mod hypergraph;
use hypergraph::{
    HypergraphProblem, SelectorRun, normalized_scope, run_selector, run_selector_with_workspace,
};

#[derive(Clone, Debug)]
struct RelatedCase {
    variable_count: usize,
    scopes: Vec<Vec<VariableId>>,
    destroy: DestroySize,
    seed: u64,
}

impl RelatedCase {
    fn from_raw(count_tag: u8, raw_scopes: Vec<Vec<u8>>, destroy_tag: u8, seed: u64) -> Self {
        let variable_count = usize::from(count_tag.rem_euclid(11));
        let scopes = raw_scopes
            .into_iter()
            .take(14)
            .filter_map(|scope| normalized_scope(scope, variable_count))
            .collect();
        let maximum_destroy = variable_count.saturating_add(3);
        let destroy_value = usize::from(destroy_tag)
            .rem_euclid(maximum_destroy)
            .saturating_add(1);
        Self {
            variable_count,
            scopes,
            destroy: DestroySize::new(
                NonZeroUsize::new(destroy_value).expect("normalized destroy sizes are nonzero"),
            ),
            seed,
        }
    }
}

fn related_cases() -> impl Strategy<Value = RelatedCase> {
    (
        any::<u8>(),
        vec(vec(any::<u8>(), 0..=20), 0..=14),
        any::<u8>(),
        any::<u64>(),
    )
        .prop_map(|(count, scopes, destroy, seed)| {
            RelatedCase::from_raw(count, scopes, destroy, seed)
        })
}

fn variable_id(slot: usize) -> VariableId {
    VariableId(u32::try_from(slot).expect("generated slots fit VariableId"))
}

fn raw_related(case: &RelatedCase, source: VariableId) -> Vec<(VariableId, u32)> {
    let mut related = Vec::new();
    for scope in &case.scopes {
        if !scope.contains(&source) {
            continue;
        }
        let arity = u32::try_from(scope.len()).expect("generated scopes fit u32");
        related.extend(
            scope
                .iter()
                .copied()
                .filter(|candidate| *candidate != source)
                .map(|candidate| (candidate, arity)),
        );
    }
    related
}

fn choose_uniform_remaining(selected: &[bool], rng: &mut DeterministicRng) -> Option<usize> {
    let remaining: Vec<usize> = selected
        .iter()
        .enumerate()
        .filter_map(|(slot, is_selected)| (!is_selected).then_some(slot))
        .collect();
    rng.choose_index(remaining.len())
        .map(|index| remaining[index])
}

fn choose_structural(
    eligible: &[(VariableId, u32)],
    minimum_arity: u32,
    rng: &mut DeterministicRng,
) -> usize {
    let maximum_floor = eligible
        .iter()
        .map(|(_candidate, arity)| dyadic_floor(*arity))
        .max()
        .expect("the structural support is nonempty");
    let weights: Vec<u128> = eligible
        .iter()
        .map(|(_candidate, arity)| {
            let occurrence_floor = dyadic_floor(*arity);
            1_u128 << (maximum_floor.trailing_zeros() - occurrence_floor.trailing_zeros())
        })
        .collect();
    let weight_total: u128 = weights.iter().sum();
    let occurrence_count = u128::try_from(eligible.len()).expect("generated length fits u128");
    let uniform_is_better =
        occurrence_count * u128::from(maximum_floor) <= u128::from(minimum_arity) * weight_total;
    loop {
        let occurrence_index = if uniform_is_better {
            rng.choose_index(eligible.len())
                .expect("the structural support is nonempty")
        } else {
            let mut ticket = rng
                .choose_u128_below(weight_total)
                .expect("positive dyadic weights have a ticket");
            weights
                .iter()
                .position(|weight| {
                    if ticket < *weight {
                        true
                    } else {
                        ticket -= *weight;
                        false
                    }
                })
                .expect("the ticket resolves in the proposal mass")
        };
        let (candidate, arity) = eligible[occurrence_index];
        let ticket = rng
            .choose_u64_below(u64::from(arity))
            .expect("valid full arity is nonzero");
        let acceptance = if uniform_is_better {
            minimum_arity
        } else {
            dyadic_floor(arity)
        };
        if ticket < u64::from(acceptance) {
            return candidate
                .slot_within(usize::MAX)
                .expect("generated candidates fit usize");
        }
    }
}

const fn dyadic_floor(arity: u32) -> u32 {
    1_u32 << arity.ilog2()
}

fn oracle_walk(
    case: &RelatedCase,
    stream: &str,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    let all_related: Vec<Vec<(VariableId, u32)>> = (0..case.variable_count)
        .map(|source| raw_related(case, variable_id(source)))
        .collect();
    assert!(
        all_related
            .iter()
            .flatten()
            .all(|(_candidate, arity)| *arity >= 2),
        "the complete provider vocabulary is valid before RNG consumption"
    );
    let mut rng = DeterministicRng::with_stream(case.seed, stream);
    let mut expected = Vec::new();
    let Some(seed_slot) = rng.choose_index(case.variable_count) else {
        return (expected, rng.evidence());
    };
    let amount = case.destroy.get().min(case.variable_count);
    let mut selected = vec![false; case.variable_count];
    selected[seed_slot] = true;
    let mut selected_slots = vec![seed_slot];
    while selected_slots.len() < amount {
        let source = variable_id(*selected_slots.last().expect("the seed exists"));
        let source_slot = source
            .slot_within(case.variable_count)
            .expect("the selected source is in range");
        let eligible: Vec<(VariableId, u32)> = all_related[source_slot]
            .iter()
            .copied()
            .filter(|(candidate, _arity)| {
                candidate
                    .slot_within(case.variable_count)
                    .is_some_and(|slot| !selected[slot])
            })
            .collect();
        let structural = rng.next_bool();
        let chosen_slot = if structural && !eligible.is_empty() {
            let minimum_arity = eligible
                .iter()
                .map(|(_candidate, arity)| *arity)
                .min()
                .expect("eligible support is nonempty");
            choose_structural(&eligible, minimum_arity, &mut rng)
        } else {
            choose_uniform_remaining(&selected, &mut rng)
                .expect("a clamped request leaves a remaining variable")
        };
        selected[chosen_slot] = true;
        selected_slots.push(chosen_slot);
    }
    expected.extend(selected_slots.into_iter().map(variable_id));
    (expected, rng.evidence())
}

fn run_direct(
    case: &RelatedCase,
    stream: &str,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    run_selector(
        &RelatedWalk,
        SelectorRun::new(
            case.variable_count,
            &case.scopes,
            case.destroy,
            case.seed,
            stream,
        ),
    )
}

fn run_direct_with_workspace(
    case: &RelatedCase,
    stream: &str,
    workspace: &mut VariableSelectionWorkspace<RelatedWalkWorkspace>,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    run_selector_with_workspace(
        &RelatedWalk,
        SelectorRun::new(
            case.variable_count,
            &case.scopes,
            case.destroy,
            case.seed,
            stream,
        ),
        workspace,
    )
}

fn declared_problem(case: &RelatedCase) -> CspProblem<u8> {
    let mut problem = CspProblem::new();
    let variable_count = u32::try_from(case.variable_count).expect("generated count fits u32");
    let variables = problem.variables(variable_count, vec![0_u8]);
    for scope in &case.scopes {
        let declared_scope: Vec<VariableId> = scope
            .iter()
            .map(|variable| {
                let slot = variable
                    .slot_within(variables.len())
                    .expect("generated scope is in range");
                variables[slot]
            })
            .collect();
        problem.constraint(declared_scope, |_values| true);
    }
    problem
}

fn run_declared(
    case: &RelatedCase,
    stream: &str,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    let problem = declared_problem(case);
    let current = RunSetupEvaluation::evaluate(&problem, vec![0_u8; case.variable_count])
        .into_parts()
        .0;
    let mut rng = DeterministicRng::with_stream(case.seed, stream);
    let mut scratch: VariableSelectionWorkspace<RelatedWalkWorkspace> =
        VariableSelectionWorkspace::new(RelatedWalkWorkspace::default());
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

/// The law: generated selection equals an independent raw-occurrence replay
/// oracle, including output order, 50/50 fallback, and RNG evidence.
fn law_walk_matches_occurrence_oracle(case: &RelatedCase) {
    let stream = "related-walk-v1/occurrence-oracle";
    let actual = run_direct(case, stream);
    let expected = oracle_walk(case, stream);
    let replayed = run_direct(case, stream);
    assert_eq!(actual, expected, "selection and replay evidence must match");
    assert_eq!(replayed, actual, "equal inputs must replay exactly");
}

/// The law: unrelated topology and arity histories cannot change the next
/// related walk, including its exact raw-occurrence replay and RNG suffix.
fn law_warmed_related_workspace_matches_fresh_and_oracle(
    target: &RelatedCase,
    history: &RelatedCase,
) {
    let mut workspace = VariableSelectionWorkspace::new(RelatedWalkWorkspace::default());
    let _history_result = run_direct_with_workspace(
        history,
        "workspace-reuse-v1/related-history",
        &mut workspace,
    );
    let warmed =
        run_direct_with_workspace(target, "workspace-reuse-v1/related-target", &mut workspace);
    let fresh = run_direct(target, "workspace-reuse-v1/related-target");
    let oracle = oracle_walk(target, "workspace-reuse-v1/related-target");
    assert_eq!(
        warmed, fresh,
        "workspace history must be semantically inert"
    );
    assert_eq!(
        warmed, oracle,
        "warmed selection must retain the raw-occurrence oracle"
    );
}

/// The law: selected output is clamped, in range, and unique.
fn law_walk_output_contract(case: &RelatedCase) {
    let (freed, _evidence) = run_direct(case, "related-walk-v1/output");
    assert_eq!(
        freed.len(),
        case.destroy.get().min(case.variable_count),
        "the output fills the clamped destroy request"
    );
    for (position, variable) in freed.iter().enumerate() {
        assert!(
            variable.slot_within(case.variable_count).is_some(),
            "every selected variable is in range"
        );
        assert!(
            !freed[..position].contains(variable),
            "the selected output is unique"
        );
    }
}

/// The law: raw direct relationships and the declared CSP route produce the
/// same output order, selection, and replay evidence when their facts agree.
fn law_direct_and_declared_routes_agree(case: &RelatedCase) {
    let stream = "related-walk-v1/direct-declared";
    assert_eq!(
        run_direct(case, stream),
        run_declared(case, stream),
        "equal relationship facts replay identically through both routes"
    );
}

/// The law: isolated variables consume one branch draw before each uniform
/// fallback and still fill every clamped request exactly.
fn law_isolated_support_falls_back_after_branch(count_tag: u8, seed: u64) {
    let count = count_tag.rem_euclid(9).saturating_add(2);
    let destroy_tag = count.saturating_sub(1);
    let case = RelatedCase::from_raw(count, Vec::new(), destroy_tag, seed);
    law_walk_matches_occurrence_oracle(&case);
    let (freed, _evidence) = run_direct(&case, "related-walk-v1/isolated-count");
    assert_eq!(
        freed.len(),
        case.variable_count,
        "uniform fallback fills the complete request"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn related_walk_matches_the_raw_occurrence_oracle(case in related_cases()) {
        law_walk_matches_occurrence_oracle(&case);
    }

    #[test]
    fn related_walk_output_obeys_the_selection_contract(case in related_cases()) {
        law_walk_output_contract(&case);
    }

    #[test]
    fn direct_and_declared_relationship_routes_agree(case in related_cases()) {
        law_direct_and_declared_routes_agree(&case);
    }

    #[test]
    fn isolated_support_falls_back_after_the_branch_draw(count in any::<u8>(), seed in any::<u64>()) {
        law_isolated_support_falls_back_after_branch(count, seed);
    }

    #[test]
    fn warmed_related_workspace_matches_fresh_and_oracle(
        target in related_cases(), history in related_cases()
    ) {
        law_warmed_related_workspace_matches_fresh_and_oracle(&target, &history);
    }
}

#[test]
fn related_walk_laws_are_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, Vec<Vec<u8>>, u8, u64)>())
        .for_each(|(count, scopes, destroy, seed)| {
            let case = RelatedCase::from_raw(*count, scopes.clone(), *destroy, *seed);
            law_walk_matches_occurrence_oracle(&case);
            law_walk_output_contract(&case);
            law_direct_and_declared_routes_agree(&case);
            law_isolated_support_falls_back_after_branch(*count, *seed);
        });
}

#[test]
fn warmed_related_workspace_matches_fresh_and_oracle_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(
            (u8, Vec<Vec<u8>>, u8, u64),
            (u8, Vec<Vec<u8>>, u8, u64),
        )>())
        .for_each(|(target, history)| {
            let target_case = RelatedCase::from_raw(target.0, target.1.clone(), target.2, target.3);
            let history_case =
                RelatedCase::from_raw(history.0, history.1.clone(), history.2, history.3);
            law_warmed_related_workspace_matches_fresh_and_oracle(&target_case, &history_case);
        });
}

#[test]
fn empty_vocabulary_consumes_no_rng() {
    let case = RelatedCase::from_raw(0, Vec::new(), u8::MAX, 13);
    let (freed, evidence) = run_direct(&case, "related-walk-v1/empty");
    assert_eq!(
        freed,
        Vec::new(),
        "an empty vocabulary returns empty output"
    );
    assert_eq!(
        evidence,
        DeterministicRng::with_stream(13, "related-walk-v1/empty").evidence(),
        "an empty vocabulary consumes no RNG"
    );
}

#[test]
fn generated_fixture_uses_only_the_related_contract() {
    fn accepts_related_problem<P: constraint_solver_lns::RelatedVariables<State = Vec<u8>>>(
        _problem: &P,
    ) {
    }
    accepts_related_problem(&HypergraphProblem::new(
        2,
        &[vec![VariableId(0), VariableId(1)]],
    ));
    let _: NoQuality = NoQuality;
}
