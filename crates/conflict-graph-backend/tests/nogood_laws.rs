// Copyright 2026 Asim Ihsan
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
// If a copy of the MPL was not distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// SPDX-License-Identifier: MPL-2.0

#![allow(missing_docs, reason = "integration test module has no public API")]
#![expect(
    clippy::expect_used,
    reason = "generated laws require valid models and non-zero request sizes"
)]
#![cfg(not(target_arch = "wasm32"))]

//! Solution-preservation and entailment laws for derived nogoods.
//!
//! The governing rule is **L1**: a learned clause must never remove a solution
//! exhaustive search finds. Everything here and in `nogood_work_laws.rs` and
//! `nogood_parity_laws.rs` is subordinate to it.
//!
//! | Law | Negative control that must kill it |
//! | --- | --- |
//! | L1 solution-set invariance | Dropping a literal from every derived cut loses solutions — verified by mutation, and by `learning_tests::a_clause_that_is_not_implied_loses_exactly_the_solutions_it_names`, which seeds a clause that is not implied and watches the named solutions disappear. |
//! | L2 entailment | L2b: dropping a literal from a derived binary clause must yield a clause some solution satisfies. |
//! | L5 retention binds | An empty store makes L2 and L2b vacuous. |

use std::num::NonZeroUsize;

use constraint_solver_model::{
    CandidateConflict, CandidateRef, CandidateSelectionCandidate, CandidateSelectionItem,
    CandidateSelectionProblem,
};

#[path = "support/families.rs"]
mod families;
#[path = "support/nogood_harness.rs"]
mod harness;

use families::Family;
use harness::{BASELINE, LEARNING, assert_same_results, oracle, run};

/// Every family the law suites range over.
fn all_families() -> impl Iterator<Item = Family> {
    families::oracle_reachable()
        .into_iter()
        .chain(families::search_heavy())
        .chain(families::leading_independent())
}

/// **L1 — the governing law.** Over the whole assignment space, the ordered
/// solution list with learning on is identical to the list with learning off
/// and to an independent exhaustive oracle's list.
#[test]
fn learning_never_removes_a_solution_exhaustive_search_finds() {
    for family in families::oracle_reachable()
        .into_iter()
        .chain(families::leading_independent())
    {
        let Family {
            problem,
            exhaustive_request,
        } = family;
        let learned = run(&problem, exhaustive_request, LEARNING);
        let baseline = run(&problem, exhaustive_request, BASELINE);
        let reference = oracle(&problem, exhaustive_request);
        assert_same_results(&problem.name, &learned.report, &baseline.report, "ablation");
        assert_same_results(&problem.name, &learned.report, &reference, "oracle");
    }
}

/// **L1 on the search-heavy families**, where no independent oracle can reach
/// the whole space. The learning-off engine is the reference, and it is itself
/// oracle-checked by L1 and by the standard-family parity law.
#[test]
fn learning_preserves_results_on_the_search_heavy_families() {
    for family in families::search_heavy() {
        let Family {
            problem,
            exhaustive_request,
        } = family;
        let learned = run(&problem, exhaustive_request, LEARNING);
        let baseline = run(&problem, exhaustive_request, BASELINE);
        assert_same_results(&problem.name, &learned.report, &baseline.report, "ablation");
    }
}

/// **L2 — entailment.** No solution satisfies every literal of a retained
/// clause. The request exhausts the tree, so `solutions()` is the complete
/// solution set.
#[test]
fn every_retained_clause_is_refuted_by_every_solution() {
    for family in all_families() {
        let learned = run(&family.problem, family.exhaustive_request, LEARNING);
        for clause in learned.learning.retained_clauses() {
            for solution in learned.report.solutions() {
                let satisfied = clause.literals().iter().all(|literal| {
                    solution.assignment().get(&literal.item) == Some(&literal.candidate)
                });
                assert!(
                    !satisfied,
                    "{}: retained clause {:?} is satisfied by {:?}",
                    family.problem.name,
                    clause.literals(),
                    solution.assignment()
                );
            }
        }
    }
}

/// **L2b — the control for L2.** Dropping a literal from a derived binary
/// clause must produce a clause that some solution satisfies; otherwise the
/// derivation is emitting clauses whose second literal carries no information
/// and L2 would pass on clauses that say nothing. Stated as an existence law
/// over the corpus, because a particular binary clause may legitimately have
/// an entailed weakening.
#[test]
fn dropping_a_literal_from_a_derived_binary_clause_loses_a_solution() {
    let mut observed_binary = 0_usize;
    let mut observed_weakening = 0_usize;
    for family in all_families() {
        let learned = run(&family.problem, family.exhaustive_request, LEARNING);
        for clause in learned.learning.retained_clauses() {
            let [left, right] = clause.literals() else {
                continue;
            };
            observed_binary += 1;
            for dropped in [left, right] {
                let survives = learned.report.solutions().iter().any(|solution| {
                    solution.assignment().get(&dropped.item) == Some(&dropped.candidate)
                });
                if survives {
                    observed_weakening += 1;
                }
            }
        }
    }
    assert!(
        observed_binary > 0,
        "the corpus must derive at least one binary clause for this control to mean anything"
    );
    assert!(
        observed_weakening > 0,
        "no derived binary clause had a satisfiable single-literal weakening: \
         the derivation is not producing clauses that need both literals"
    );
}

/// **L5 — the entailment laws bind.** L2 and L2b say nothing about a store
/// that retained nothing, so the corpus must retain clauses.
#[test]
fn the_corpus_retains_clauses_so_the_entailment_laws_bind() {
    let mut retained = 0_u64;
    for family in all_families() {
        let counters = *run(&family.problem, family.exhaustive_request, LEARNING)
            .learning
            .work();
        retained += counters.retained_unit + counters.retained_binary;
    }
    assert!(retained > 0, "the corpus must retain at least one clause");
}

/// Random binary CSP generator, mirroring `mac_laws.rs` so the two law files
/// exercise the same instance family.
fn random_binary(bits: &[bool], item_count: usize) -> CandidateSelectionProblem {
    let mut problem =
        CandidateSelectionProblem::new("nogood-law").with_items((0..item_count).map(|item| {
            CandidateSelectionItem::new(
                format!("i{item}"),
                ["c0", "c1"]
                    .into_iter()
                    .map(CandidateSelectionCandidate::new)
                    .collect(),
            )
        }));
    let mut bit = 0_usize;
    for left in 0..item_count {
        for right in (left + 1)..item_count {
            for left_candidate in 0_usize..2_usize {
                for right_candidate in 0_usize..2_usize {
                    if bits.get(bit).copied().unwrap_or(false) {
                        problem = problem.with_conflict(CandidateConflict::new(
                            CandidateRef::new(format!("i{left}"), format!("c{left_candidate}")),
                            CandidateRef::new(format!("i{right}"), format!("c{right_candidate}")),
                        ));
                    }
                    bit += 1;
                }
            }
        }
    }
    problem
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(96))]

    /// **L1 and L2 on generated instances.** The fixed families are hand-built
    /// and could all share a structure that hides a defect; the generator does
    /// not.
    #[test]
    fn learning_preserves_generated_binary_csp_results(
        bits in proptest::collection::vec(proptest::prelude::any::<bool>(), 0..40),
        item_count in 1_usize..=5_usize,
    ) {
        let problem = random_binary(&bits, item_count);
        let requested = NonZeroUsize::new(1_usize << item_count).expect("whole space");
        let learned = run(&problem, requested, LEARNING);
        let baseline = run(&problem, requested, BASELINE);
        let reference = oracle(&problem, requested);
        proptest::prop_assert_eq!(learned.report.status(), baseline.report.status());
        proptest::prop_assert_eq!(learned.report.status(), reference.status());
        proptest::prop_assert_eq!(learned.report.pool_status(), reference.pool_status());
        proptest::prop_assert_eq!(learned.report.solutions(), reference.solutions());
        for clause in learned.learning.retained_clauses() {
            for solution in learned.report.solutions() {
                let satisfied = clause.literals().iter().all(|literal| {
                    solution.assignment().get(&literal.item) == Some(&literal.candidate)
                });
                proptest::prop_assert!(
                    !satisfied,
                    "generated instance: a retained clause is satisfied by a solution"
                );
            }
        }
    }
}
