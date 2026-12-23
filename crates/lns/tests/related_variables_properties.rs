// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

//! Static-relationship laws over generated declared hypergraphs.
//!
//! The invariant scans the declarations directly. Production reaches the same
//! stream through its incident-constraint index, so generated cases exercise
//! two independent routes to the contract.

#![allow(
    clippy::expect_used,
    reason = "law scaffolding fails loudly when a generated fixture exceeds its bounds"
)]

use constraint_solver_lns::{
    CspProblem, EvaluationContext, Problem as _, RelatedVariables as _, VariableId,
};
use proptest::{
    collection::vec,
    prelude::{Just, ProptestConfig, Strategy, prop_assert, prop_assert_eq, proptest},
    test_runner::{TestCaseError, TestCaseResult},
};

#[derive(Clone, Debug)]
struct RelatedCase {
    variable_count: usize,
    scopes: Vec<Vec<usize>>,
    prefix: Vec<(VariableId, u32)>,
}

fn related_cases() -> impl Strategy<Value = RelatedCase> {
    (5_usize..=10).prop_flat_map(|variable_count| {
        let active_variables = variable_count.saturating_sub(2);
        let longest_scope = active_variables.saturating_mul(2);
        (
            Just(variable_count),
            vec(
                vec(0_usize..active_variables, 1_usize..=longest_scope),
                0_usize..=16,
            ),
            vec((0_u32..20, 0_u32..20), 0_usize..=4),
        )
            .prop_map(|(count, raw_scopes, raw_prefix)| {
                let unary_only = count.saturating_sub(2);
                let mut scopes = vec![vec![2, 1, 0], vec![0, 1], vec![unary_only]];
                scopes.extend(
                    raw_scopes
                        .into_iter()
                        .map(|raw_scope| stable_unique(raw_scope, count)),
                );
                let mut prefix = vec![(VariableId(u32::MAX), 77)];
                prefix.extend(
                    raw_prefix
                        .into_iter()
                        .map(|(variable, arity)| (VariableId(variable), arity)),
                );
                RelatedCase {
                    variable_count: count,
                    scopes,
                    prefix,
                }
            })
    })
}

fn stable_unique(raw_scope: Vec<usize>, variable_count: usize) -> Vec<usize> {
    let mut seen = vec![false; variable_count];
    raw_scope
        .into_iter()
        .filter(|slot| {
            let first_occurrence = !seen[*slot];
            seen[*slot] = true;
            first_occurrence
        })
        .collect()
}

fn oracle_stream(case: &RelatedCase, query: VariableId) -> Vec<(VariableId, u32)> {
    let mut expected = case.prefix.clone();
    let Some(query_slot) = query.slot_within(case.variable_count) else {
        return expected;
    };
    for scope in &case.scopes {
        if !scope.contains(&query_slot) {
            continue;
        }
        let arity = u32::try_from(scope.len()).expect("generated arities fit u32");
        expected.extend(
            scope
                .iter()
                .filter(|slot| **slot != query_slot)
                .map(|slot| {
                    (
                        VariableId(u32::try_from(*slot).expect("generated slots fit u32")),
                        arity,
                    )
                }),
        );
    }
    expected
}

/// For every generated declaration and query, the indexed producer equals a
/// full declaration scan, including order, multiplicity, arity, and prefix.
fn declared_relationship_stream_invariant(case: &RelatedCase) -> TestCaseResult {
    let mut problem = CspProblem::new();
    let variable_count = u32::try_from(case.variable_count)
        .map_err(|_error| TestCaseError::fail("generated variable counts must fit u32"))?;
    let variables = problem.variables(variable_count, vec![0_u8, 1]);
    for scope in &case.scopes {
        let variable_scope = scope.iter().map(|slot| variables[*slot]).collect();
        problem.constraint(variable_scope, |_values| true);
    }

    let (evaluation, _) = problem.evaluate_with_work(
        &vec![0_u8; case.variable_count],
        EvaluationContext::RunSetup,
    );
    prop_assert!(evaluation.conflicts().is_empty());

    let first_unknown = VariableId(variable_count);
    let valid_queries = (0..case.variable_count)
        .map(|slot| VariableId(u32::try_from(slot).expect("generated variable slots fit u32")));
    for query in valid_queries.chain([first_unknown, VariableId(u32::MAX)]) {
        let expected = oracle_stream(case, query);
        let mut actual = case.prefix.clone();
        problem.related(query, &mut actual);
        prop_assert_eq!(actual, expected);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn declared_relationship_stream_matches_a_full_scan(case in related_cases()) {
        declared_relationship_stream_invariant(&case)?;
    }
}
