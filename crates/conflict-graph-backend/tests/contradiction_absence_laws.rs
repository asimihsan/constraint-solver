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

//! Laws relating the retained-contradiction absence reason to what was observed.
//!
//! The absence reason is a claim about what a solve *did*, so a report whose
//! `empty_domain_prunes` counter is non-zero cannot say `NotObserved` without
//! stating the opposite of what happened. These laws run on the canonical
//! non-domain CP families — colouring, cliques, pigeonhole, n-queens, latin
//! squares, map colouring — under both inference policies, so no fixture's
//! shape can decide the outcome.
//!
//! One **law** in the repository's sense — a generated space, not an example —
//! plus the fixed-corpus **contract tests** that make its two sides concrete.
//!
//! | Check | Kind | What actually kills it |
//! | --- | --- | --- |
//! | `the_absence_reason_agrees_with_the_counters_on_every_generated_problem` | law (proptest) | Any constant reason, in either direction, on either side of the wire. |
//! | `absence_reason_agrees_with_the_observed_prune_count` | contract test | A constant `InferenceNotRetained`. **Not** a constant `NotObserved`: a healthy contradictory solve retains its chain, so this check never sees an absent reason beside a prune. |
//! | `the_corpus_witnesses_both_a_contradiction_free_and_a_contradictory_solve` | contract test | A constant `InferenceNotRetained`; it also stops the check above from being vacuous. |
//! | `the_absence_reason_round_trips_through_the_portable_report` | contract test | Nothing on its own — it decodes exactly what the validator produced. Its control is the next row. |
//! | `a_decoded_report_may_not_contradict_its_own_counters` | contract test | A constant `NotObserved`, and a lifecycle validator that accepts any reason. |
//! | `the_same_rewriting_with_the_honest_disposition_still_decodes` | control | A validator that rejects the wire form rather than the disagreement. |
//!
//! What none of these cover: the `Absent(InferenceNotRetained)` combination is
//! unreachable from a healthy engine solve, because the first contradiction of
//! a solve always seals a non-empty logical trail. It is reachable on the
//! report-failure path, and that path is pinned by
//! `report_contract_tests::failed_report_names_an_observed_contradiction_it_did_not_retain`.

use std::num::NonZeroUsize;

use constraint_solver_conflict_graph_backend::{
    ConflictGraphCandidateSelectionBackend, InferencePolicy,
};
use constraint_solver_model::{
    BackendEvidence, CandidateConflict, CandidateRef, CandidateSelectionBackend as _,
    CandidateSelectionCandidate, CandidateSelectionContradictionAbsence, CandidateSelectionItem,
    CandidateSelectionPoolReport, CandidateSelectionProblem,
    CandidateSelectionRetainedContradiction, CandidateSelectionSearchWork,
    CandidateSelectionSolveRequest, CpSolveBudget, ValidatedCandidateModel,
};
use proptest::prelude::*;

#[path = "support/families.rs"]
mod families;

use families::Family;

const POLICIES: [InferencePolicy; 2] = [
    InferencePolicy::SingletonClosure,
    InferencePolicy::MaintainingArcConsistency,
];

fn solve(
    problem: &CandidateSelectionProblem,
    requested: NonZeroUsize,
    policy: InferencePolicy,
) -> CandidateSelectionPoolReport {
    ConflictGraphCandidateSelectionBackend::with_inference(policy)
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

fn work(report: &CandidateSelectionPoolReport) -> CandidateSelectionSearchWork {
    report
        .evidence()
        .iter()
        .find_map(|evidence| {
            if let BackendEvidence::CandidateSelectionSearchWork { work, .. } = evidence {
                return Some(*work);
            }
            None
        })
        .expect("a terminated search publishes work counters")
}

fn retained(report: &CandidateSelectionPoolReport) -> CandidateSelectionRetainedContradiction {
    report
        .evidence()
        .iter()
        .find_map(BackendEvidence::candidate_selection_retained_contradiction)
        .expect("a terminated search publishes a retention disposition")
        .clone()
}

fn all_families() -> impl Iterator<Item = Family> {
    families::oracle_reachable()
        .into_iter()
        .chain(families::search_heavy())
        .chain(families::leading_independent())
}

/// **L1 — the absence reason agrees with the observed prune count.**
///
/// `NotObserved` requires zero empty-domain prunes and `InferenceNotRetained`
/// requires at least one. A conflict-graph solve always publishes counters, so
/// `CountersUnavailable` and `SearchNotStarted` are both wrong answers here.
#[test]
fn absence_reason_agrees_with_the_observed_prune_count() {
    for policy in POLICIES {
        for Family {
            problem,
            exhaustive_request,
        } in all_families()
        {
            let report = solve(&problem, exhaustive_request, policy);
            let prunes = work(&report).empty_domain_prunes;
            match retained(&report) {
                CandidateSelectionRetainedContradiction::Replayable { .. } => {}
                CandidateSelectionRetainedContradiction::Absent(
                    CandidateSelectionContradictionAbsence::NotObserved,
                ) => assert_eq!(
                    prunes, 0,
                    "{} under {policy:?} reported NotObserved after {prunes} empty-domain prunes",
                    problem.name
                ),
                CandidateSelectionRetainedContradiction::Absent(
                    CandidateSelectionContradictionAbsence::InferenceNotRetained,
                ) => assert!(
                    prunes > 0,
                    "{} under {policy:?} reported an unretained inference with no prune",
                    problem.name
                ),
                CandidateSelectionRetainedContradiction::Absent(other) => panic!(
                    "{} under {policy:?} published counters, so {other:?} cannot be its reason",
                    problem.name
                ),
            }
        }
    }
}

/// **L2 — both sides of L1 are actually witnessed by the corpus.**
///
/// Without this, a constant `NotObserved` would satisfy L1 on any corpus whose
/// families never empty a domain, which is exactly how a reason that ignores
/// the state passes for one that reads it.
#[test]
fn the_corpus_witnesses_both_a_contradiction_free_and_a_contradictory_solve() {
    for policy in POLICIES {
        let quiet = families::coloring("pigeonhole-sat", 2, 2, &[(0, 1)]);
        let quiet_report = solve(&quiet, NonZeroUsize::new(4).expect("four"), policy);
        assert_eq!(
            work(&quiet_report).empty_domain_prunes,
            0,
            "pigeonhole-sat must not empty a domain under {policy:?}"
        );
        assert_eq!(
            retained(&quiet_report),
            CandidateSelectionRetainedContradiction::Absent(
                CandidateSelectionContradictionAbsence::NotObserved
            ),
            "a solve that observed nothing must say so under {policy:?}"
        );

        let loud = families::clique("pigeonhole-unsat", 3, 2);
        let loud_report = solve(&loud, NonZeroUsize::new(8).expect("eight"), policy);
        assert!(
            work(&loud_report).empty_domain_prunes > 0,
            "pigeonhole-unsat must empty a domain under {policy:?}"
        );
        assert!(
            matches!(
                retained(&loud_report),
                CandidateSelectionRetainedContradiction::Replayable { .. }
            ),
            "a solve that observed a contradiction must retain or name it under {policy:?}"
        );
    }
}

/// **L3 — the reason survives the portable round trip.**
///
/// The decoder is the one path that can name an absence reason directly rather
/// than deriving it, so it re-checks the same correspondence.
#[test]
fn the_absence_reason_round_trips_through_the_portable_report() {
    for policy in POLICIES {
        for problem in [
            families::coloring("pigeonhole-sat", 2, 2, &[(0, 1)]),
            families::clique("pigeonhole-unsat", 3, 2),
            families::queens(6),
        ] {
            let report = solve(&problem, NonZeroUsize::new(64).expect("sixty-four"), policy);
            let portable = serde_json::to_string(&report).expect("report serializes");
            let restored: CandidateSelectionPoolReport =
                serde_json::from_str(&portable).expect("report deserializes");
            assert_eq!(restored, report, "{} under {policy:?}", problem.name);
        }
    }
}

/// Replaces the retained-contradiction disposition inside a serialized report.
///
/// Reaching into the wire form is the point: in-process construction can no
/// longer name an absence reason at all, so the only way to build the
/// disagreement the decoder must reject is to write it into the JSON.
fn with_retained_disposition(
    report: &CandidateSelectionPoolReport,
    replacement: serde_json::Value,
) -> serde_json::Value {
    let mut encoded = serde_json::to_value(report).expect("report serializes");
    let evidence = encoded
        .get_mut("evidence")
        .and_then(serde_json::Value::as_array_mut)
        .expect("a report carries an evidence array");
    let entry = evidence
        .iter_mut()
        .find_map(|event| event.get_mut("CandidateSelectionRetainedContradiction"))
        .expect("a terminated report publishes a retention disposition");
    entry
        .as_object_mut()
        .expect("the retention event is an object")
        .insert("retained".to_owned(), replacement);
    encoded
}

/// **L4 — a decoded report may not name a reason its own counters refute.**
///
/// The positive round trip above passes whether or not the decoder checks
/// anything, because it decodes exactly what the validator produced. This is
/// the control: the same report with a hand-written disposition must be
/// rejected, once for each way of disagreeing with a counter-bearing
/// traversal.
#[test]
fn a_decoded_report_may_not_contradict_its_own_counters() {
    let contradictory = families::clique("pigeonhole-unsat", 3, 2);
    let report = solve(
        &contradictory,
        NonZeroUsize::new(8).expect("eight"),
        InferencePolicy::MaintainingArcConsistency,
    );
    assert!(
        work(&report).empty_domain_prunes > 0,
        "the poisoned payloads below are only meaningful over observed prunes"
    );
    for poison in [
        serde_json::json!({ "Absent": "NotObserved" }),
        serde_json::json!({ "Absent": "CountersUnavailable" }),
        serde_json::json!({ "Absent": "SearchNotStarted" }),
    ] {
        let encoded = with_retained_disposition(&report, poison.clone());
        assert!(
            serde_json::from_value::<CandidateSelectionPoolReport>(encoded).is_err(),
            "a counter-bearing report must not decode with retention {poison}"
        );
    }
}

/// Control for the check above: on **the same contradictory report**, the one
/// honest absent disposition — the reason its own counters derive — still
/// decodes.
///
/// Using the same report matters. A control built from a different, quieter
/// report would prove only that some report decodes; it would not separate
/// "the validator rejects a disagreement" from "the validator rejects a
/// rewritten disposition".
#[test]
fn the_same_rewriting_with_the_honest_disposition_still_decodes() {
    let contradictory = families::clique("pigeonhole-unsat", 3, 2);
    let report = solve(
        &contradictory,
        NonZeroUsize::new(8).expect("eight"),
        InferencePolicy::MaintainingArcConsistency,
    );
    assert!(
        work(&report).empty_domain_prunes > 0,
        "the honest reason below is only honest over an observed prune"
    );
    let honest = serde_json::json!({ "Absent": "InferenceNotRetained" });
    let encoded = with_retained_disposition(&report, honest);
    let decoded: CandidateSelectionPoolReport =
        serde_json::from_value(encoded).expect("the derived reason round trips");
    assert!(
        matches!(
            decoded
                .evidence()
                .iter()
                .find_map(BackendEvidence::candidate_selection_retained_contradiction),
            Some(CandidateSelectionRetainedContradiction::Absent(
                CandidateSelectionContradictionAbsence::InferenceNotRetained
            ))
        ),
        "the decoded report must carry the reason that was written into it"
    );
}

/// A random binary CSP over `item_count` two-valued items.
///
/// Deliberately not one of the named families: the generated space has to
/// contain instances that empty a domain and instances that do not, in
/// proportions no fixture author chose.
fn generated_problem(bits: &[bool], item_count: usize) -> CandidateSelectionProblem {
    let mut problem =
        CandidateSelectionProblem::new("generated").with_items((0..item_count).map(|item| {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// **The law.** Over a generated space of binary CSPs, under both
    /// inference policies: a published absence reason always names what the
    /// published counters say, and a wire payload that names anything else is
    /// refused.
    ///
    /// Non-vacuity is asserted rather than hoped for: the run records whether
    /// the space produced both a contradiction-free and a contradictory solve,
    /// and the final assertion fails if it did not.
    #[test]
    fn the_absence_reason_agrees_with_the_counters_on_every_generated_problem(
        bits in prop::collection::vec(any::<bool>(), 0..25),
        item_count in 1_usize..=4_usize,
    ) {
        let problem = generated_problem(&bits, item_count);
        let requested = NonZeroUsize::new(1_usize << item_count).expect("nonzero product");
        let mut saw_quiet = false;
        let mut saw_contradiction = false;
        for policy in POLICIES {
            let report = solve(&problem, requested, policy);
            let prunes = work(&report).empty_domain_prunes;
            match retained(&report) {
                CandidateSelectionRetainedContradiction::Replayable { .. } => {
                    saw_contradiction = true;
                    prop_assert!(prunes > 0, "a retained chain requires an observed prune");
                }
                CandidateSelectionRetainedContradiction::Absent(reason) => {
                    let expected = if prunes == 0 {
                        saw_quiet = true;
                        CandidateSelectionContradictionAbsence::NotObserved
                    } else {
                        saw_contradiction = true;
                        CandidateSelectionContradictionAbsence::InferenceNotRetained
                    };
                    prop_assert_eq!(reason, expected);
                }
            }

            let honest = if prunes == 0 {
                serde_json::json!({ "Absent": "NotObserved" })
            } else {
                serde_json::json!({ "Absent": "InferenceNotRetained" })
            };
            let encoded = with_retained_disposition(&report, honest.clone());
            prop_assert!(
                serde_json::from_value::<CandidateSelectionPoolReport>(encoded).is_ok(),
                "the derived reason must decode"
            );
            for poison in [
                serde_json::json!({ "Absent": "NotObserved" }),
                serde_json::json!({ "Absent": "InferenceNotRetained" }),
                serde_json::json!({ "Absent": "CountersUnavailable" }),
                serde_json::json!({ "Absent": "SearchNotStarted" }),
            ] {
                if poison == honest {
                    continue;
                }
                let poisoned = with_retained_disposition(&report, poison.clone());
                prop_assert!(
                    serde_json::from_value::<CandidateSelectionPoolReport>(poisoned).is_err(),
                    "a report with {} prunes must not decode with retention {}",
                    prunes,
                    poison
                );
            }
        }
        prop_assert!(
            saw_quiet || saw_contradiction,
            "the generated space must produce at least one solve of either shape"
        );
    }
}
