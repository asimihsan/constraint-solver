// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for incidence-weighted destroy-set selection.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding constrains generated values before constructing fixtures"
)]

use std::num::{NonZeroU64, NonZeroUsize};

use bolero::generator::gen_arbitrary;
use constraint_solver_lns::{
    ConflictedK, DestroySize, DeterministicRng, IncidenceWeighted, IncidenceWeightedWorkspace,
    RandomK, ReproducibleRng as _, VariableId, VariableSelectionWorkspace, WeightedSampleExt as _,
};
use proptest::{
    collection::vec,
    prelude::{ProptestConfig, Strategy, any, proptest},
};

#[path = "support/hypergraph.rs"]
mod hypergraph;
use hypergraph::{
    HypergraphProblem, SelectorRun, normalized_scope, run_selector as run_hypergraph,
    run_selector_with_workspace,
};

#[derive(Clone, Debug)]
struct SelectionCase {
    variable_count: usize,
    scopes: Vec<Vec<VariableId>>,
    floor: NonZeroU64,
    destroy: DestroySize,
    seed: u64,
}

impl SelectionCase {
    fn from_raw(
        count_tag: u8,
        raw_scopes: Vec<Vec<u8>>,
        raw_floor: u64,
        destroy_tag: u8,
        seed: u64,
    ) -> Self {
        let variable_count = usize::from(count_tag.rem_euclid(13));
        let scopes = raw_scopes
            .into_iter()
            .take(16)
            .filter_map(|raw_scope| normalized_scope(raw_scope, variable_count))
            .collect();
        let floor = NonZeroU64::new(raw_floor).unwrap_or(NonZeroU64::MIN);
        let maximum_destroy = variable_count.saturating_add(3);
        let destroy_value = usize::from(destroy_tag)
            .rem_euclid(maximum_destroy)
            .saturating_add(1);
        let destroy = DestroySize::new(
            NonZeroUsize::new(destroy_value).expect("normalized destroy sizes are nonzero"),
        );
        Self {
            variable_count,
            scopes,
            floor,
            destroy,
            seed,
        }
    }
}

fn selection_cases() -> impl Strategy<Value = SelectionCase> {
    (
        any::<u8>(),
        vec(vec(any::<u8>(), 0..=24), 0..=16),
        any::<u64>(),
        any::<u8>(),
        any::<u64>(),
    )
        .prop_map(|(count, scopes, floor, destroy, seed)| {
            SelectionCase::from_raw(count, scopes, floor, destroy, seed)
        })
}

fn oracle_weights(case: &SelectionCase) -> Vec<u128> {
    let mut incidence = vec![0_u128; case.variable_count];
    for scope in &case.scopes {
        for variable in scope {
            let slot = variable
                .slot_within(case.variable_count)
                .expect("normalized scopes stay within the vocabulary");
            incidence[slot] = incidence[slot]
                .checked_add(1)
                .expect("generated conflict counts fit u128");
        }
    }
    incidence
        .into_iter()
        .map(|count| count + u128::from(case.floor.get()))
        .collect()
}

fn run_selector(
    selector: &impl constraint_solver_lns::SelectFreed<HypergraphProblem>,
    case: &SelectionCase,
    stream: &str,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    run_hypergraph(
        selector,
        SelectorRun::new(
            case.variable_count,
            &case.scopes,
            case.destroy,
            case.seed,
            stream,
        ),
    )
}

fn oracle_run(
    case: &SelectionCase,
    stream: &str,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    let weights = oracle_weights(case);
    let amount = case.destroy.get().min(case.variable_count);
    let mut oracle_rng = DeterministicRng::with_stream(case.seed, stream);
    let selected = weights
        .sample_weighted_indices_without_replacement(amount, &mut oracle_rng)
        .expect("positive-floor oracle weights satisfy the generated request");
    let expected = selected
        .into_iter()
        .map(|slot| VariableId(u32::try_from(slot).expect("generated slots fit VariableId")))
        .collect();
    (expected, oracle_rng.evidence())
}

/// The law: generated weighted selection equals an independent raw-scope
/// incidence recount followed by the shared exact sampler, including selection
/// order and post-call RNG evidence.
fn law_weighted_selection_matches_raw_scope_oracle(case: &SelectionCase) {
    let selector = IncidenceWeighted::with_floor(case.floor);
    let (actual, actual_evidence) = run_selector(&selector, case, "incidence-weighted-v1/weighted");
    let (replayed, replayed_evidence) =
        run_selector(&selector, case, "incidence-weighted-v1/weighted");

    let (expected, expected_evidence) = oracle_run(case, "incidence-weighted-v1/weighted");

    assert_eq!(
        actual, expected,
        "selection must match the raw-scope oracle"
    );
    assert_eq!(
        actual_evidence, expected_evidence,
        "selection must consume the oracle's exact RNG suffix"
    );
    assert_eq!(replayed, actual, "the same seed and stream must replay");
    assert_eq!(
        replayed_evidence, actual_evidence,
        "replay must end at the same RNG position"
    );
}

/// The law: unrelated smaller/larger selection histories cannot change the
/// next weighted selection or RNG suffix, which still matches the independent
/// raw-scope incidence oracle.
fn law_warmed_weighted_workspace_matches_fresh_and_oracle(
    target: &SelectionCase,
    history: &SelectionCase,
) {
    let mut workspace = VariableSelectionWorkspace::new(IncidenceWeightedWorkspace::default());
    let history_selector = IncidenceWeighted::with_floor(history.floor);
    let _history_result = run_selector_with_workspace(
        &history_selector,
        SelectorRun::new(
            history.variable_count,
            &history.scopes,
            history.destroy,
            history.seed,
            "workspace-reuse-v1/incidence-history",
        ),
        &mut workspace,
    );
    let selector = IncidenceWeighted::with_floor(target.floor);
    let warmed = run_selector_with_workspace(
        &selector,
        SelectorRun::new(
            target.variable_count,
            &target.scopes,
            target.destroy,
            target.seed,
            "workspace-reuse-v1/incidence-target",
        ),
        &mut workspace,
    );
    let fresh = run_selector(&selector, target, "workspace-reuse-v1/incidence-target");
    let oracle = oracle_run(target, "workspace-reuse-v1/incidence-target");
    assert_eq!(
        warmed, fresh,
        "workspace history must be semantically inert"
    );
    assert_eq!(
        warmed, oracle,
        "warmed selection must retain the raw-scope oracle"
    );
}

/// The law: every generated weighted output is clamped, distinct, and within
/// the authoritative legal-variable vocabulary.
fn law_weighted_output_contract(case: &SelectionCase) {
    let (freed, _evidence) = run_selector(
        &IncidenceWeighted::with_floor(case.floor),
        case,
        "incidence-weighted-v1/suffix",
    );
    assert_eq!(
        freed.len(),
        case.destroy.get().min(case.variable_count),
        "the appended suffix is clamped to the vocabulary"
    );
    for (position, variable) in freed.iter().enumerate() {
        assert!(
            variable.slot_within(case.variable_count).is_some(),
            "every selected variable belongs to the vocabulary"
        );
        assert!(
            !freed[..position].contains(variable),
            "selection is without replacement"
        );
    }
}

/// The law: the explicit corners delegate exactly to the provided selectors,
/// including selected order and post-call RNG evidence.
fn law_corners_delegate_to_provided_selectors(case: &SelectionCase) {
    let (random_corner, random_corner_evidence) = run_selector(
        &IncidenceWeighted::random_k_corner(),
        case,
        "incidence-weighted-v1/random-corner",
    );
    let (random, random_evidence) =
        run_selector(&RandomK, case, "incidence-weighted-v1/random-corner");
    assert_eq!(
        random_corner, random,
        "RandomK corner preserves exact order"
    );
    assert_eq!(
        random_corner_evidence, random_evidence,
        "RandomK corner preserves exact RNG evidence"
    );

    let (conflicted_corner, conflicted_corner_evidence) = run_selector(
        &IncidenceWeighted::conflicted_k_corner(),
        case,
        "incidence-weighted-v1/conflicted-corner",
    );
    let (conflicted, conflicted_evidence) = run_selector(
        &ConflictedK,
        case,
        "incidence-weighted-v1/conflicted-corner",
    );
    assert_eq!(
        conflicted_corner, conflicted,
        "ConflictedK corner preserves exact order"
    );
    assert_eq!(
        conflicted_corner_evidence, conflicted_evidence,
        "ConflictedK corner preserves exact RNG evidence"
    );
}

/// The law: the complete `u32` vocabulary and incidence range plus any nonzero
/// `u64` floor fit both each weight and the sampler's checked `u128` total.
#[expect(
    clippy::non_zero_suggestions,
    reason = "the arithmetic oracle deliberately proves the plain u128 sampler envelope"
)]
fn law_weight_arithmetic_is_representable(variable_count: u32, incidence: u32, raw_floor: u64) {
    let floor = NonZeroU64::new(raw_floor).unwrap_or(NonZeroU64::MIN);
    let weight = u128::from(incidence)
        .checked_add(u128::from(floor.get()))
        .expect("u32 incidence plus u64 floor fits u128");
    let total = u128::from(variable_count)
        .checked_mul(weight)
        .expect("generated vocabulary total fits u128");
    let maximum_weight = u128::from(u32::MAX) + u128::from(u64::MAX);
    let maximum_total = u128::from(u32::MAX)
        .checked_mul(maximum_weight)
        .expect("the maximum supported vocabulary total fits u128");
    assert!(
        weight <= maximum_weight,
        "each weight fits the proven maximum"
    );
    assert!(
        total <= maximum_total,
        "every generated total fits the envelope"
    );
    assert!(maximum_total > 0, "the maximum envelope is non-vacuous");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn weighted_selection_matches_raw_scope_oracle(case in selection_cases()) {
        law_weighted_selection_matches_raw_scope_oracle(&case);
    }

    #[test]
    fn conflict_free_selection_matches_uniform_raw_scope_oracle(
        mut case in selection_cases()
    ) {
        case.scopes.clear();
        law_weighted_selection_matches_raw_scope_oracle(&case);
    }

    #[test]
    fn weighted_output_obeys_the_selection_contract(case in selection_cases()) {
        law_weighted_output_contract(&case);
    }

    #[test]
    fn corners_delegate_to_provided_selectors(case in selection_cases()) {
        law_corners_delegate_to_provided_selectors(&case);
    }

    #[test]
    fn weight_arithmetic_fits_the_upstream_sampler(
        variable_count in any::<u32>(), incidence in any::<u32>(), floor in any::<u64>()
    ) {
        law_weight_arithmetic_is_representable(variable_count, incidence, floor);
    }

    #[test]
    fn warmed_weighted_workspace_matches_fresh_and_oracle(
        target in selection_cases(), history in selection_cases()
    ) {
        law_warmed_weighted_workspace_matches_fresh_and_oracle(&target, &history);
    }
}

#[test]
fn weighted_selection_matches_raw_scope_oracle_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, Vec<Vec<u8>>, u64, u8, u64)>())
        .for_each(|(count, scopes, floor, destroy, seed)| {
            let case = SelectionCase::from_raw(*count, scopes.clone(), *floor, *destroy, *seed);
            law_weighted_selection_matches_raw_scope_oracle(&case);
            law_weighted_output_contract(&case);
        });
}

#[test]
fn warmed_weighted_workspace_matches_fresh_and_oracle_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(
            (u8, Vec<Vec<u8>>, u64, u8, u64),
            (u8, Vec<Vec<u8>>, u64, u8, u64),
        )>())
        .for_each(|(target, history)| {
            let target_case =
                SelectionCase::from_raw(target.0, target.1.clone(), target.2, target.3, target.4);
            let history_case = SelectionCase::from_raw(
                history.0,
                history.1.clone(),
                history.2,
                history.3,
                history.4,
            );
            law_warmed_weighted_workspace_matches_fresh_and_oracle(&target_case, &history_case);
        });
}

#[test]
fn conflict_free_selection_matches_uniform_raw_scope_oracle_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, u64, u8, u64)>())
        .for_each(|(count, floor, destroy, seed)| {
            let case = SelectionCase::from_raw(*count, Vec::new(), *floor, *destroy, *seed);
            law_weighted_selection_matches_raw_scope_oracle(&case);
        });
}

#[test]
fn corners_delegate_to_provided_selectors_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, Vec<Vec<u8>>, u64, u8, u64)>())
        .for_each(|(count, scopes, floor, destroy, seed)| {
            let case = SelectionCase::from_raw(*count, scopes.clone(), *floor, *destroy, *seed);
            law_corners_delegate_to_provided_selectors(&case);
        });
}

#[test]
fn weight_arithmetic_fits_the_upstream_sampler_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u32, u32, u64)>())
        .for_each(|&(variable_count, incidence, floor)| {
            law_weight_arithmetic_is_representable(variable_count, incidence, floor);
        });
}
