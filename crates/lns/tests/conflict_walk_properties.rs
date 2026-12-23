// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Generated laws for conflict-frontier destroy-set selection.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding constrains generated values before constructing fixtures"
)]

use std::{collections::VecDeque, num::NonZeroUsize};

use bolero::generator::gen_arbitrary;
use constraint_solver_lns::{
    ConflictWalk, DestroySize, DeterministicRng, ReproducibleRng as _, VariableId,
};
use proptest::{
    collection::vec,
    prelude::{ProptestConfig, Strategy, any, proptest},
};

#[path = "support/hypergraph.rs"]
mod hypergraph;
use hypergraph::{SelectorRun, normalized_scope, run_selector as run_hypergraph};

#[derive(Clone, Debug)]
struct WalkCase {
    variable_count: usize,
    scopes: Vec<Vec<VariableId>>,
    destroy: DestroySize,
    seed: u64,
}

impl WalkCase {
    fn from_raw(count_tag: u8, raw_scopes: Vec<Vec<u8>>, destroy_tag: u8, seed: u64) -> Self {
        let variable_count = usize::from(count_tag.rem_euclid(13));
        let scopes: Vec<Vec<VariableId>> = raw_scopes
            .into_iter()
            .take(16)
            .filter_map(|scope| normalized_scope(scope, variable_count))
            .collect();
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
            destroy,
            seed,
        }
    }
}

fn variable_id(slot: usize) -> VariableId {
    VariableId(u32::try_from(slot).expect("generated slots fit VariableId"))
}

fn walk_cases() -> impl Strategy<Value = WalkCase> {
    (
        any::<u8>(),
        vec(vec(any::<u8>(), 0..=24), 0..=16),
        any::<u8>(),
        any::<u64>(),
    )
        .prop_map(|(count, scopes, destroy, seed)| WalkCase::from_raw(count, scopes, destroy, seed))
}

fn conflict_support(variable_count: usize, scopes: &[Vec<VariableId>]) -> Vec<bool> {
    let mut support = vec![false; variable_count];
    for scope in scopes {
        for variable in scope {
            let slot = variable
                .slot_within(variable_count)
                .expect("normalized scopes stay in range");
            support[slot] = true;
        }
    }
    support
}

fn raw_clique(variable_count: usize, scopes: &[Vec<VariableId>]) -> Vec<Vec<bool>> {
    let mut adjacency = vec![vec![false; variable_count]; variable_count];
    for scope in scopes {
        for (left_position, left) in scope.iter().enumerate() {
            let left_slot = left
                .slot_within(variable_count)
                .expect("normalized scopes stay in range");
            for right in &scope[left_position.saturating_add(1)..] {
                let right_slot = right
                    .slot_within(variable_count)
                    .expect("normalized scopes stay in range");
                adjacency[left_slot][right_slot] = true;
                adjacency[right_slot][left_slot] = true;
            }
        }
    }
    adjacency
}

fn run_selector(
    case: &WalkCase,
    stream: &str,
) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    run_hypergraph(
        &ConflictWalk,
        SelectorRun::new(
            case.variable_count,
            &case.scopes,
            case.destroy,
            case.seed,
            stream,
        ),
    )
}

fn oracle_walk(case: &WalkCase, stream: &str) -> (Vec<VariableId>, deterministic_rng::RngEvidence) {
    let support = conflict_support(case.variable_count, &case.scopes);
    let adjacency = raw_clique(case.variable_count, &case.scopes);
    let seed_pool: Vec<usize> = support
        .iter()
        .enumerate()
        .filter_map(|(slot, is_supported)| is_supported.then_some(slot))
        .collect();
    let mut rng = DeterministicRng::with_stream(case.seed, stream);
    let mut expected = Vec::new();
    let Some(seed_index) = rng.choose_index(seed_pool.len()) else {
        return (expected, rng.evidence());
    };
    let seed_slot = seed_pool[seed_index];
    let amount = case.destroy.get().min(case.variable_count);
    let mut selected = vec![false; case.variable_count];
    selected[seed_slot] = true;
    let mut suffix = vec![seed_slot];
    while suffix.len() < amount {
        let frontier: Vec<usize> = (0..case.variable_count)
            .filter(|candidate| {
                !selected[*candidate] && suffix.iter().any(|prior| adjacency[*candidate][*prior])
            })
            .collect();
        let Some(frontier_index) = rng.choose_index(frontier.len()) else {
            break;
        };
        let chosen = frontier[frontier_index];
        selected[chosen] = true;
        suffix.push(chosen);
    }
    expected.extend(suffix.into_iter().map(variable_id));
    (expected, rng.evidence())
}

fn component_size(seed: usize, adjacency: &[Vec<bool>]) -> usize {
    let mut reached = vec![false; adjacency.len()];
    let mut queue = VecDeque::from([seed]);
    reached[seed] = true;
    while let Some(current) = queue.pop_front() {
        for (neighbor, linked) in adjacency[current].iter().enumerate() {
            if *linked && !reached[neighbor] {
                reached[neighbor] = true;
                queue.push_back(neighbor);
            }
        }
    }
    reached.into_iter().filter(|is_reached| *is_reached).count()
}

/// The law: generated selection equals an independent simple-clique frontier
/// oracle, including canonical output order and post-call RNG evidence.
fn law_walk_matches_raw_clique_oracle(case: &WalkCase) {
    let stream = "conflict-walk-v1/raw-clique";
    let (actual, actual_evidence) = run_selector(case, stream);
    let (expected, expected_evidence) = oracle_walk(case, stream);
    let (replayed, replayed_evidence) = run_selector(case, stream);
    assert_eq!(
        actual, expected,
        "selection must match the raw clique oracle"
    );
    assert_eq!(
        actual_evidence, expected_evidence,
        "RNG evidence must match"
    );
    assert_eq!(replayed, actual, "equal inputs must replay the output");
    assert_eq!(
        replayed_evidence, actual_evidence,
        "replay evidence must match"
    );
}

/// The law: generated output stays unique, in-range and conflicted-only, grows
/// from the whole connected frontier, and underfills exactly at the chosen
/// seed component boundary.
fn law_walk_output_contract(case: &WalkCase) {
    let (freed, _evidence) = run_selector(case, "conflict-walk-v1/output");
    let support = conflict_support(case.variable_count, &case.scopes);
    let adjacency = raw_clique(case.variable_count, &case.scopes);
    for (position, variable) in freed.iter().enumerate() {
        let slot = variable
            .slot_within(case.variable_count)
            .expect("every selected variable is in range");
        assert!(support[slot], "every selected variable is conflicted");
        assert!(
            !freed[..position].contains(variable),
            "the output remains distinct"
        );
        if position > 0 {
            assert!(
                freed[..position].iter().any(|prior| {
                    let prior_slot = prior
                        .slot_within(case.variable_count)
                        .expect("prior selection is in range");
                    adjacency[slot][prior_slot]
                }),
                "every later selection comes from the connected frontier"
            );
        }
    }
    let expected_len = freed.first().map_or(0, |seed| {
        let seed_slot = seed
            .slot_within(case.variable_count)
            .expect("the seed is in range");
        case.destroy
            .get()
            .min(component_size(seed_slot, &adjacency))
    });
    assert_eq!(
        freed.len(),
        expected_len,
        "underfill is exactly component-bounded"
    );
}

/// The law: declaration order, scope order, and duplicate complete conflicts
/// cannot change a simple canonical clique walk or its RNG evidence.
fn law_walk_is_canonical_under_scope_representation(case: &WalkCase) {
    let mut transformed = case.clone();
    transformed.scopes.reverse();
    for scope in &mut transformed.scopes {
        scope.reverse();
    }
    let duplicates = transformed.scopes.clone();
    transformed.scopes.extend(duplicates);
    let original = run_selector(case, "conflict-walk-v1/canonical");
    let represented = run_selector(&transformed, "conflict-walk-v1/canonical");
    assert_eq!(
        represented, original,
        "simple clique semantics are canonical"
    );
}

/// The law: a destroy request spanning two nonempty components stops at the
/// selected component instead of scatter-filling from the other one.
fn law_disconnected_walk_underfills(seed: u64) {
    let case = WalkCase::from_raw(4, vec![vec![0, 1], vec![2, 3]], 3, seed);
    let (freed, _evidence) = run_selector(&case, "conflict-walk-v1/disconnected");
    assert_eq!(freed.len(), 2, "the selected binary component has size two");
}

/// The law: conflict-free selection returns empty output and consumes no RNG,
/// while a unary violated component selects exactly its seed.
fn law_empty_and_unary_boundaries(variable_count_tag: u8, seed: u64) {
    let conflict_free =
        WalkCase::from_raw(variable_count_tag, Vec::new(), variable_count_tag, seed);
    law_walk_matches_raw_clique_oracle(&conflict_free);
    law_walk_output_contract(&conflict_free);
    let (free_output, free_evidence) = run_selector(&conflict_free, "conflict-walk-v1/boundary");
    let untouched = DeterministicRng::with_stream(seed, "conflict-walk-v1/boundary");
    assert_eq!(free_output, Vec::new(), "conflict-free selection is empty");
    assert_eq!(
        free_evidence,
        untouched.evidence(),
        "empty support consumes no RNG"
    );

    let unary = WalkCase::from_raw(1, vec![vec![0]], u8::MAX, seed);
    let (unary_output, _unary_evidence) = run_selector(&unary, "conflict-walk-v1/unary");
    assert_eq!(
        unary_output,
        [VariableId(0)],
        "a unary component underfills to one"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn conflict_walk_matches_the_raw_clique_oracle(case in walk_cases()) {
        law_walk_matches_raw_clique_oracle(&case);
    }

    #[test]
    fn conflict_walk_output_obeys_the_frontier_contract(case in walk_cases()) {
        law_walk_output_contract(&case);
    }

    #[test]
    fn conflict_walk_is_invariant_to_scope_representation(case in walk_cases()) {
        law_walk_is_canonical_under_scope_representation(&case);
    }

    #[test]
    fn disconnected_conflict_walk_underfills_at_its_component(seed in any::<u64>()) {
        law_disconnected_walk_underfills(seed);
    }

    #[test]
    fn conflict_free_and_unary_boundaries_are_exact(
        count in any::<u8>(), seed in any::<u64>()
    ) {
        law_empty_and_unary_boundaries(count, seed);
    }
}

#[test]
fn conflict_walk_laws_are_driven_by_bolero() {
    bolero::check!()
        .with_generator(gen_arbitrary::<(u8, Vec<Vec<u8>>, u8, u64)>())
        .for_each(|(count, scopes, destroy, seed)| {
            let case = WalkCase::from_raw(*count, scopes.clone(), *destroy, *seed);
            law_walk_matches_raw_clique_oracle(&case);
            law_walk_output_contract(&case);
            law_walk_is_canonical_under_scope_representation(&case);
            law_disconnected_walk_underfills(*seed);
            law_empty_and_unary_boundaries(*count, *seed);
        });
}
