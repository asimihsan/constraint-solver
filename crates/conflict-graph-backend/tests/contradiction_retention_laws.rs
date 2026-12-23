// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at
// https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "laws require valid models and non-zero request sizes"
)]
#![cfg(not(target_arch = "wasm32"))]

//! Which contradiction a solve keeps, and that the report says which rule kept
//! it.
//!
//! The rule used to be a bare condition repeated at two seal sites — `if
//! matches!(self.retained_contradiction, Absent)`, which is "keep the first"
//! written twice and named nowhere. A reader holding a chain could not tell
//! which rule produced it, and no caller could ask for a different one.
//!
//! | Check | Kind | What kills it |
//! | --- | --- | --- |
//! | `each_policy_selects_the_chain_it_claims_on_every_generated_problem` | law (proptest) | Any policy that ignores its own rule; each value is checked against the others on the same solve. |
//! | `the_report_names_the_rule_that_selected_the_chain` | contract | Publishing a chain without its rule, or with a constant rule. |
//! | `every_policy_retains_a_replayable_chain` | contract | A policy that seals a chain the inventory cannot replay — which is how a later-conflict rule would fail if the trail were truncated under it. |
//! | `the_retention_rule_does_not_change_the_solutions` | contract | A rule that affects the search rather than only the diagnosis. |

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
};
use constraint_solver_model::{
    BackendEvidence, CandidateConflict, CandidateRef, CandidateSelectionBackend as _,
    CandidateSelectionCandidate, CandidateSelectionContradiction,
    CandidateSelectionContradictionRetention, CandidateSelectionItem, CandidateSelectionPoolReport,
    CandidateSelectionProblem, CandidateSelectionRetainedContradiction,
    CandidateSelectionSolveRequest, CpSolveBudget, ValidatedCandidateModel,
};
use proptest::prelude::*;

#[path = "support/families.rs"]
mod families;

const POLICIES: [CandidateSelectionContradictionRetention; 3] = [
    CandidateSelectionContradictionRetention::FirstObserved,
    CandidateSelectionContradictionRetention::LastObserved,
    CandidateSelectionContradictionRetention::ShortestChain,
];

fn solve(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    retention: CandidateSelectionContradictionRetention,
) -> CandidateSelectionPoolReport {
    ConflictGraphCandidateSelectionBackend::with_inference(InferencePolicy::SingletonClosure)
        .with_contradiction_retention(retention)
        .solve_request(
            CandidateSelectionSolveRequest::builder()
                .model(ValidatedCandidateModel::new(problem).expect("valid model"))
                .budget(CpSolveBudget::Unbounded)
                .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
                    requested,
                    constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
                ))
                .build(),
        )
        .into_pool_report()
}

/// The retained chain and the rule the report says selected it.
fn retained(
    report: &CandidateSelectionPoolReport,
) -> Option<(
    CandidateSelectionContradictionRetention,
    CandidateSelectionContradiction,
)> {
    let disposition = report
        .evidence()
        .iter()
        .find_map(BackendEvidence::candidate_selection_retained_contradiction)?;
    match disposition {
        CandidateSelectionRetainedContradiction::Replayable { retention, chain } => {
            Some((*retention, chain.as_ref().clone()))
        }
        CandidateSelectionRetainedContradiction::Absent(_) => None,
    }
}

fn chain_length(chain: &CandidateSelectionContradiction) -> usize {
    chain.transitions().count()
}

/// A clique colouring, which derives many contradictions of differing lengths.
fn contradictory() -> CandidateSelectionProblem {
    families::clique("coloring-clique-k5-k4", 5, 4)
}

/// **The law: every policy selects the chain it claims, on every generated
/// problem where the choice can differ.**
///
/// Stated relationally, because "the shortest" and "the last" are only
/// meaningful against each other. On one solve:
///
/// - `ShortestChain` never returns a longer chain than either other policy.
/// - `FirstObserved` and `LastObserved` disagree whenever more than one
///   contradiction was derived and they are not the same one.
///
/// Each value is therefore its own negative control: the assertions compare
/// the same instance under a different value, and a policy that ignored its
/// rule would have to coincide with two others at once.
#[test]
fn each_policy_selects_the_chain_it_claims_on_every_generated_problem() {
    let mut differing = 0_usize;
    for seed in 0..24_u64 {
        let problem = families::fixed_binary_csp(families::RandomBinaryCsp {
            name: "generated-retention",
            items: 5,
            domain: 3,
            density_percent: 70,
            fan_out: 2,
            seed,
        });
        let requested = NonZeroUsize::new(64).expect("sixty-four");
        let first = retained(&solve(
            &problem,
            requested,
            CandidateSelectionContradictionRetention::FirstObserved,
        ));
        let last = retained(&solve(
            &problem,
            requested,
            CandidateSelectionContradictionRetention::LastObserved,
        ));
        let shortest = retained(&solve(
            &problem,
            requested,
            CandidateSelectionContradictionRetention::ShortestChain,
        ));

        // Either every policy retained something or none did: the *choice* of
        // rule cannot decide whether a contradiction was observed.
        assert_eq!(
            first.is_some(),
            last.is_some(),
            "seed {seed}: retention decided whether anything was observed"
        );
        assert_eq!(first.is_some(), shortest.is_some(), "seed {seed}");

        let (Some((_, first_chain)), Some((_, last_chain)), Some((_, shortest_chain))) =
            (first, last, shortest)
        else {
            continue;
        };
        let shortest_length = chain_length(&shortest_chain);
        assert!(
            shortest_length <= chain_length(&first_chain),
            "seed {seed}: ShortestChain kept a longer chain than FirstObserved"
        );
        assert!(
            shortest_length <= chain_length(&last_chain),
            "seed {seed}: ShortestChain kept a longer chain than LastObserved"
        );
        if first_chain != last_chain {
            differing += 1;
        }
    }
    assert!(
        differing > 0,
        "no generated instance distinguished FirstObserved from LastObserved, so the \
         comparisons above proved nothing about the rules"
    );
}

/// **The report names the rule that selected the chain.**
///
/// A reader holding a chain must be able to tell which rule produced it
/// without reading the engine, and the name must be the rule that was actually
/// in force rather than a constant.
#[test]
fn the_report_names_the_rule_that_selected_the_chain() {
    let problem = contradictory();
    let requested = NonZeroUsize::new(1024).expect("a thousand");
    for retention in POLICIES {
        let report = solve(&problem, requested, retention);
        let (named, _) = retained(&report).expect("this instance derives a contradiction");
        assert_eq!(
            named, retention,
            "the report must name the rule that was in force"
        );
    }
}

/// **Every policy retains a chain the inventory can replay.**
///
/// The rule decides *which* contradiction is kept; it must not affect whether
/// the kept one is sound. This is the check a later-conflict rule would fail if
/// it sealed against a trail that had since been rewound.
#[test]
fn every_policy_retains_a_replayable_chain() {
    let problem = contradictory();
    let requested = NonZeroUsize::new(1024).expect("a thousand");
    for retention in POLICIES {
        let report = solve(&problem, requested, retention);
        let (_, chain) = retained(&report).expect("this instance derives a contradiction");
        let replay = CandidateSelectionSolveRequest::builder()
            .model(ValidatedCandidateModel::new(&problem).expect("valid model"))
            .budget(CpSolveBudget::Unbounded)
            .pool(constraint_solver_model::CandidateSelectionPoolRequest::new(
                NonZeroUsize::MIN,
                constraint_solver_model::CandidateSelectionPoolPolicy::CanonicalAssignmentOrder,
            ))
            .build()
            .replay_contradiction(&chain);
        assert!(
            replay.is_ok(),
            "{retention:?} retained a chain that does not replay: {replay:?}"
        );
    }
}

/// **The rule does not change the answer.**
///
/// Retention is diagnosis, not search. Two solves that differ only in which
/// contradiction they keep must return the same ordered solutions.
#[test]
fn the_retention_rule_does_not_change_the_solutions() {
    let problem = families::latin_square(3);
    let requested = NonZeroUsize::new(0x4000).expect("sixteen thousand");
    let baseline = solve(
        &problem,
        requested,
        CandidateSelectionContradictionRetention::FirstObserved,
    );
    for retention in POLICIES {
        let report = solve(&problem, requested, retention);
        assert_eq!(report.status(), baseline.status(), "{retention:?} status");
        assert_eq!(
            report.solutions(),
            baseline.solutions(),
            "{retention:?} ordered solution list"
        );
    }
    assert!(
        !baseline.solutions().is_empty(),
        "the comparison must be over a non-empty solution list"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// **The law, over a generated space: the named rule and the retained chain
    /// always agree, and the shortest rule is never beaten.**
    #[test]
    fn the_named_rule_and_the_retained_chain_agree(
        bits in prop::collection::vec(any::<bool>(), 0..17),
        item_count in 2_usize..=3_usize,
    ) {
        let mut problem = CandidateSelectionProblem::new("retention-law")
            .with_items((0..item_count).map(|item| {
                CandidateSelectionItem::new(
                    format!("i{item}"),
                    ["c0", "c1"]
                        .into_iter()
                        .map(CandidateSelectionCandidate::new)
                        .collect(),
                )
            }));
        let mut bit = 0;
        for left in 0..item_count {
            for right in (left + 1)..item_count {
                for left_candidate in 0_usize..2_usize {
                    for right_candidate in 0_usize..2_usize {
                        if bits.get(bit).copied().unwrap_or(false) {
                            problem = problem.with_conflict(CandidateConflict::new(
                                CandidateRef::new(
                                    format!("i{left}"),
                                    format!("c{left_candidate}"),
                                ),
                                CandidateRef::new(
                                    format!("i{right}"),
                                    format!("c{right_candidate}"),
                                ),
                            ));
                        }
                        bit += 1;
                    }
                }
            }
        }
        let requested = NonZeroUsize::new(1_usize << item_count).expect("nonzero product");
        let mut lengths = Vec::with_capacity(POLICIES.len());
        for retention in POLICIES {
            let report = solve(&problem, requested, retention);
            if let Some((named, chain)) = retained(&report) {
                prop_assert_eq!(named, retention);
                lengths.push((retention, chain_length(&chain)));
            }
        }
        if let Some((_, shortest)) = lengths
            .iter()
            .find(|(retention, _)| {
                *retention == CandidateSelectionContradictionRetention::ShortestChain
            })
        {
            for (retention, length) in &lengths {
                prop_assert!(
                    shortest <= length,
                    "ShortestChain kept a longer chain than {:?}",
                    retention
                );
            }
        }
    }
}
